//! Motion estimation on the optical flow engine of NVIDIA RTX cards.
//!
//! Uses the standard Vulkan extension `VK_NV_optical_flow` (part of the
//! public Vulkan specification, implemented by NVIDIA's driver on RTX 30
//! series and newer). No NVIDIA SDK code or library is used or shipped.
//!
//! Data path for each captured frame:
//! 1. wgpu packs the half-resolution luma into a buffer (`pack.wgsl`) and submits;
//! 2. here, on wgpu's graphics queue: copy that buffer into an R8 image;
//! 3. on the optical flow queue: estimate forward and backward flow between the
//!    previous and the current image, one vector per 4x4 block;
//! 4. back on the graphics queue: copy both flow images into wgpu buffers;
//! 5. wgpu unpacks them into the flow textures (`unpack.wgsl`) that the
//!    interpolation shader already uses.
//! Global memory barriers at the start and end of our command buffers order
//! them against wgpu's work on the same queue.
// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::{anyhow, bail, Context, Result};
use ash::vk;
use wgpu::hal::api::Vulkan;

/// What the device was opened with, so a session can be made later.
#[derive(Clone, Copy, Debug)]
pub struct NvOfCaps {
    pub of_family: u32,
    pub min_size: (u32, u32),
    pub max_size: (u32, u32),
}

static QUEUE_PRIORITY: [f32; 1] = [1.0];

/// Checks whether this adapter can run hardware optical flow. Returns the
/// queue family and limits, or why not.
pub fn probe(adapter: &wgpu::Adapter) -> Result<NvOfCaps> {
    let info = adapter.get_info();
    if info.backend != wgpu::Backend::Vulkan {
        bail!("needs the Vulkan backend");
    }
    if info.vendor != crate::NVIDIA {
        bail!("not an NVIDIA card");
    }
    let hal = unsafe { adapter.as_hal::<Vulkan>() }.context("no Vulkan adapter")?;
    let shared = hal.shared_instance();
    let instance = shared.raw_instance();
    let pd = hal.raw_physical_device();
    unsafe {
        let props = instance.get_physical_device_properties(pd);
        if props.api_version < vk::API_VERSION_1_3 {
            bail!("needs Vulkan 1.3");
        }
        let exts = instance.enumerate_device_extension_properties(pd)?;
        let has = exts.iter().any(|e| e.extension_name_as_c_str() == Ok(ash::nv::optical_flow::NAME));
        if !has {
            bail!("the driver doesn't offer VK_NV_optical_flow (RTX 30 series or newer and a recent driver are needed)");
        }
        let mut of_feat = vk::PhysicalDeviceOpticalFlowFeaturesNV::default();
        let mut f2 = vk::PhysicalDeviceFeatures2::default().push_next(&mut of_feat);
        instance.get_physical_device_features2(pd, &mut f2);
        if of_feat.optical_flow != vk::TRUE {
            bail!("optical flow feature not available");
        }
        let mut of_props = vk::PhysicalDeviceOpticalFlowPropertiesNV::default();
        let mut p2 = vk::PhysicalDeviceProperties2::default().push_next(&mut of_props);
        instance.get_physical_device_properties2(pd, &mut p2);
        if of_props.bidirectional_flow_supported != vk::TRUE {
            bail!("bidirectional optical flow not supported");
        }
        if !of_props.supported_output_grid_sizes.contains(vk::OpticalFlowGridSizeFlagsNV::TYPE_4X4) {
            bail!("4x4 flow grid not supported");
        }
        let families = instance.get_physical_device_queue_family_properties(pd);
        let of_family = families
            .iter()
            .position(|f| f.queue_flags.contains(vk::QueueFlags::OPTICAL_FLOW_NV))
            .context("no optical flow queue")? as u32;
        if of_family == 0 {
            // wgpu uses family 0; we need a separate queue.
            bail!("optical flow shares wgpu's queue family");
        }
        // Formats we rely on.
        let ofi = ash::nv::optical_flow::Instance::new(shared.entry(), instance);
        let formats = |usage| -> Vec<vk::Format> {
            let info = vk::OpticalFlowImageFormatInfoNV::default().usage(usage);
            let mut n = 0u32;
            let _ = (ofi.fp().get_physical_device_optical_flow_image_formats_nv)(pd, &info, &mut n, std::ptr::null_mut());
            let mut v = vec![vk::OpticalFlowImageFormatPropertiesNV::default(); n as usize];
            let _ = (ofi.fp().get_physical_device_optical_flow_image_formats_nv)(pd, &info, &mut n, v.as_mut_ptr());
            v.truncate(n as usize);
            v.into_iter().map(|p| p.format).collect()
        };
        if !formats(vk::OpticalFlowUsageFlagsNV::INPUT).contains(&vk::Format::R8_UNORM) {
            bail!("R8 input not supported");
        }
        if !formats(vk::OpticalFlowUsageFlagsNV::OUTPUT).contains(&vk::Format::R16G16_S10_5_NV) {
            bail!("S10.5 flow output not supported");
        }
        Ok(NvOfCaps {
            of_family,
            min_size: (of_props.min_width, of_props.min_height),
            max_size: (of_props.max_width, of_props.max_height),
        })
    }
}

/// Opens the device with the optical flow extension, feature and queue added.
pub fn open_device(adapter: &wgpu::Adapter, caps: NvOfCaps, desc: &wgpu::DeviceDescriptor) -> Result<(wgpu::Device, wgpu::Queue)> {
    let hal = unsafe { adapter.as_hal::<Vulkan>() }.context("no Vulkan adapter")?;
    let of_family = caps.of_family;
    let callback = Box::new(move |args: wgpu::hal::vulkan::CreateDeviceCallbackArgs| {
        args.extensions.push(ash::nv::optical_flow::NAME);
        args.queue_create_infos.push(vk::DeviceQueueCreateInfo::default().queue_family_index(of_family).queue_priorities(&QUEUE_PRIORITY));
        // Lives as long as the process; created once per device.
        let feat: &'static mut vk::PhysicalDeviceOpticalFlowFeaturesNV<'static> =
            Box::leak(Box::new(vk::PhysicalDeviceOpticalFlowFeaturesNV::default().optical_flow(true)));
        let ci = *args.create_info;
        *args.create_info = ci.push_next(feat);
    });
    let open = unsafe { hal.open_with_callback(desc.required_features, &desc.required_limits, &desc.memory_hints, Some(callback)) }
        .map_err(|e| anyhow!("couldn't open the device with optical flow: {e}"))?;
    drop(hal);
    let (device, queue) = unsafe { adapter.create_device_from_hal(open, desc) }?;
    Ok((device, queue))
}

struct Img {
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
}

/// One optical flow session for a fixed input size.
pub struct NvOf {
    _device: wgpu::Device,
    dev: ash::Device,
    of: ash::nv::optical_flow::Device,
    gfx_queue: vk::Queue,
    of_queue: vk::Queue,
    gfx_pool: vk::CommandPool,
    of_pool: vk::CommandPool,
    cmd_in: vk::CommandBuffer,
    cmd_of: vk::CommandBuffer,
    cmd_out: vk::CommandBuffer,
    sem_in: vk::Semaphore,
    sem_of: vk::Semaphore,
    fence: vk::Fence,
    fence_pending: bool,
    session: vk::OpticalFlowSessionNV,
    inputs: [Img; 2],
    flow_fwd: Img,
    flow_bwd: Img,
    pub size: (u32, u32),
    pub grid: (u32, u32),
    /// Bytes per row of the packed luma buffer (multiple of 4).
    pub in_pitch: u32,
}

impl NvOf {
    pub fn new(device: &wgpu::Device, caps: NvOfCaps, size: (u32, u32), quality: crate::FlowQuality) -> Result<NvOf> {
        if size.0 < caps.min_size.0 || size.1 < caps.min_size.1 || size.0 > caps.max_size.0 || size.1 > caps.max_size.1 {
            bail!("frame size {size:?} outside the optical flow engine's range");
        }
        let hal = unsafe { device.as_hal::<Vulkan>() }.context("no Vulkan device")?;
        let dev = hal.raw_device().clone();
        let instance = hal.shared_instance().raw_instance().clone();
        let pd = hal.raw_physical_device();
        let gfx_family = hal.queue_family_index();
        let gfx_queue = hal.raw_queue();
        drop(hal);
        let of = ash::nv::optical_flow::Device::new(&instance, &dev);
        let mem_props = unsafe { instance.get_physical_device_memory_properties(pd) };
        let families = [gfx_family, caps.of_family];

        unsafe {
            let of_queue = dev.get_device_queue(caps.of_family, 0);
            let pool = |family| {
                dev.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(family).flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER), None)
            };
            let gfx_pool = pool(gfx_family)?;
            let of_pool = pool(caps.of_family)?;
            let alloc = |p, n| dev.allocate_command_buffers(&vk::CommandBufferAllocateInfo::default().command_pool(p).level(vk::CommandBufferLevel::PRIMARY).command_buffer_count(n));
            let g = alloc(gfx_pool, 2)?;
            let o = alloc(of_pool, 1)?;
            let sem = || dev.create_semaphore(&vk::SemaphoreCreateInfo::default(), None);
            let sem_in = sem()?;
            let sem_of = sem()?;
            let fence = dev.create_fence(&vk::FenceCreateInfo::default(), None)?;

            let make = |w: u32, h: u32, format: vk::Format, of_usage: vk::OpticalFlowUsageFlagsNV, usage: vk::ImageUsageFlags| -> Result<Img> {
                let mut fmt = vk::OpticalFlowImageFormatInfoNV::default().usage(of_usage);
                let ci = vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D { width: w, height: h, depth: 1 })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(usage)
                    .sharing_mode(vk::SharingMode::CONCURRENT)
                    .queue_family_indices(&families)
                    .initial_layout(vk::ImageLayout::UNDEFINED)
                    .push_next(&mut fmt);
                let image = dev.create_image(&ci, None)?;
                let req = dev.get_image_memory_requirements(image);
                let ty = (0..mem_props.memory_type_count)
                    .find(|&i| req.memory_type_bits & (1 << i) != 0 && mem_props.memory_types[i as usize].property_flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL))
                    .context("no device memory for optical flow images")?;
                let memory = dev.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(ty), None)?;
                dev.bind_image_memory(image, memory, 0)?;
                let view = dev.create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(format)
                        .subresource_range(vk::ImageSubresourceRange { aspect_mask: vk::ImageAspectFlags::COLOR, base_mip_level: 0, level_count: 1, base_array_layer: 0, layer_count: 1 }),
                    None,
                )?;
                Ok(Img { image, memory, view })
            };
            let grid = (size.0.div_ceil(4), size.1.div_ceil(4));
            let input = || make(size.0, size.1, vk::Format::R8_UNORM, vk::OpticalFlowUsageFlagsNV::INPUT, vk::ImageUsageFlags::TRANSFER_DST);
            let output = || make(grid.0, grid.1, vk::Format::R16G16_S10_5_NV, vk::OpticalFlowUsageFlagsNV::OUTPUT, vk::ImageUsageFlags::TRANSFER_SRC);
            let inputs = [input()?, input()?];
            let flow_fwd = output()?;
            let flow_bwd = output()?;

            let level = match quality {
                crate::FlowQuality::Performance => vk::OpticalFlowPerformanceLevelNV::FAST,
                crate::FlowQuality::Balanced => vk::OpticalFlowPerformanceLevelNV::MEDIUM,
                crate::FlowQuality::Quality => vk::OpticalFlowPerformanceLevelNV::SLOW,
            };
            let sci = vk::OpticalFlowSessionCreateInfoNV::default()
                .width(size.0)
                .height(size.1)
                .image_format(vk::Format::R8_UNORM)
                .flow_vector_format(vk::Format::R16G16_S10_5_NV)
                .output_grid_size(vk::OpticalFlowGridSizeFlagsNV::TYPE_4X4)
                .performance_level(level)
                .flags(vk::OpticalFlowSessionCreateFlagsNV::BOTH_DIRECTIONS);
            let mut session = vk::OpticalFlowSessionNV::null();
            (of.fp().create_optical_flow_session_nv)(dev.handle(), &sci, std::ptr::null(), &mut session)
                .result()
                .context("couldn't create the optical flow session")?;

            let me = NvOf {
                _device: device.clone(),
                dev,
                of,
                gfx_queue,
                of_queue,
                gfx_pool,
                of_pool,
                cmd_in: g[0],
                cmd_of: o[0],
                cmd_out: g[1],
                sem_in,
                sem_of,
                fence,
                fence_pending: false,
                session,
                inputs,
                flow_fwd,
                flow_bwd,
                size,
                grid,
                in_pitch: size.0.div_ceil(4) * 4,
            };
            me.init_layouts()?;
            Ok(me)
        }
    }

    unsafe fn begin(&self, cmd: vk::CommandBuffer) -> Result<()> {
        self.dev.reset_command_buffer(cmd, vk::CommandBufferResetFlags::empty())?;
        self.dev.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))?;
        Ok(())
    }

    unsafe fn global_barrier(&self, cmd: vk::CommandBuffer, src: (vk::PipelineStageFlags, vk::AccessFlags), dst: (vk::PipelineStageFlags, vk::AccessFlags)) {
        let b = vk::MemoryBarrier::default().src_access_mask(src.1).dst_access_mask(dst.1);
        self.dev.cmd_pipeline_barrier(cmd, src.0, dst.0, vk::DependencyFlags::empty(), &[b], &[], &[]);
    }

    /// Moves all images to GENERAL once; they stay there.
    unsafe fn init_layouts(&self) -> Result<()> {
        let cmd = self.cmd_in;
        self.begin(cmd)?;
        let imgs = [&self.inputs[0], &self.inputs[1], &self.flow_fwd, &self.flow_bwd];
        let barriers: Vec<_> = imgs
            .iter()
            .map(|i| {
                vk::ImageMemoryBarrier::default()
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::GENERAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(i.image)
                    .subresource_range(vk::ImageSubresourceRange { aspect_mask: vk::ImageAspectFlags::COLOR, base_mip_level: 0, level_count: 1, base_array_layer: 0, layer_count: 1 })
                    .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)
            })
            .collect();
        self.dev.cmd_pipeline_barrier(cmd, vk::PipelineStageFlags::TOP_OF_PIPE, vk::PipelineStageFlags::ALL_COMMANDS, vk::DependencyFlags::empty(), &[], &[], &barriers);
        self.dev.end_command_buffer(cmd)?;
        self.dev.queue_submit(self.gfx_queue, &[vk::SubmitInfo::default().command_buffers(&[cmd])], self.fence)?;
        self.dev.wait_for_fences(&[self.fence], true, u64::MAX)?;
        self.dev.reset_fences(&[self.fence])?;
        Ok(())
    }

    fn wait_previous(&mut self) -> Result<()> {
        if self.fence_pending {
            unsafe {
                self.dev.wait_for_fences(&[self.fence], true, u64::MAX)?;
                self.dev.reset_fences(&[self.fence])?;
            }
            self.fence_pending = false;
        }
        Ok(())
    }

    /// Runs steps 2 to 4. `luma` holds the packed current frame (already
    /// submitted by wgpu); `slot` alternates 0/1; `prev_valid` is false for
    /// the first frame. Flow lands in `out_fwd` (previous -> current) and
    /// `out_bwd` (current -> previous).
    pub fn run(&mut self, luma: &wgpu::Buffer, slot: usize, prev_valid: bool, out_fwd: &wgpu::Buffer, out_bwd: &wgpu::Buffer) -> Result<()> {
        self.wait_previous()?;
        let raw = |b: &wgpu::Buffer| unsafe { b.as_hal::<Vulkan>().map(|h| h.raw_handle()) };
        let luma = raw(luma).context("luma buffer")?;
        let out_fwd = raw(out_fwd).context("flow buffer")?;
        let out_bwd = raw(out_bwd).context("flow buffer")?;
        let sub = vk::ImageSubresourceLayers { aspect_mask: vk::ImageAspectFlags::COLOR, mip_level: 0, base_array_layer: 0, layer_count: 1 };
        let all_w = (vk::PipelineStageFlags::ALL_COMMANDS, vk::AccessFlags::MEMORY_WRITE | vk::AccessFlags::MEMORY_READ);
        let xfer = (vk::PipelineStageFlags::TRANSFER, vk::AccessFlags::TRANSFER_READ | vk::AccessFlags::TRANSFER_WRITE);
        unsafe {
            // 2. Upload into this slot's R8 image.
            let cmd = self.cmd_in;
            self.begin(cmd)?;
            self.global_barrier(cmd, all_w, xfer);
            let region = vk::BufferImageCopy::default()
                .buffer_row_length(self.in_pitch)
                .image_subresource(sub)
                .image_extent(vk::Extent3D { width: self.size.0, height: self.size.1, depth: 1 });
            self.dev.cmd_copy_buffer_to_image(cmd, luma, self.inputs[slot].image, vk::ImageLayout::GENERAL, &[region]);
            self.global_barrier(cmd, xfer, all_w);
            self.dev.end_command_buffer(cmd)?;
            if !prev_valid {
                self.dev.queue_submit(self.gfx_queue, &[vk::SubmitInfo::default().command_buffers(&[cmd])], self.fence)?;
                self.fence_pending = true;
                return Ok(());
            }
            self.dev.queue_submit(self.gfx_queue, &[vk::SubmitInfo::default().command_buffers(&[cmd]).signal_semaphores(&[self.sem_in])], vk::Fence::null())?;

            // 3. Optical flow: input = previous frame, reference = current.
            let bind = |point, img: &Img| {
                (self.of.fp().bind_optical_flow_session_image_nv)(self.dev.handle(), self.session, point, img.view, vk::ImageLayout::GENERAL).result()
            };
            bind(vk::OpticalFlowSessionBindingPointNV::INPUT, &self.inputs[1 - slot])?;
            bind(vk::OpticalFlowSessionBindingPointNV::REFERENCE, &self.inputs[slot])?;
            bind(vk::OpticalFlowSessionBindingPointNV::FLOW_VECTOR, &self.flow_fwd)?;
            bind(vk::OpticalFlowSessionBindingPointNV::BACKWARD_FLOW_VECTOR, &self.flow_bwd)?;
            let cmd = self.cmd_of;
            self.begin(cmd)?;
            let exec = vk::OpticalFlowExecuteInfoNV::default();
            (self.of.fp().cmd_optical_flow_execute_nv)(cmd, self.session, &exec);
            self.dev.end_command_buffer(cmd)?;
            let wait_stage = [vk::PipelineStageFlags::ALL_COMMANDS];
            self.dev.queue_submit(
                self.of_queue,
                &[vk::SubmitInfo::default().command_buffers(&[cmd]).wait_semaphores(&[self.sem_in]).wait_dst_stage_mask(&wait_stage).signal_semaphores(&[self.sem_of])],
                vk::Fence::null(),
            )?;

            // 4. Copy both flow fields into wgpu's buffers.
            let cmd = self.cmd_out;
            self.begin(cmd)?;
            self.global_barrier(cmd, all_w, xfer);
            let region = vk::BufferImageCopy::default()
                .buffer_row_length(self.grid.0)
                .image_subresource(sub)
                .image_extent(vk::Extent3D { width: self.grid.0, height: self.grid.1, depth: 1 });
            self.dev.cmd_copy_image_to_buffer(cmd, self.flow_fwd.image, vk::ImageLayout::GENERAL, out_fwd, &[region]);
            self.dev.cmd_copy_image_to_buffer(cmd, self.flow_bwd.image, vk::ImageLayout::GENERAL, out_bwd, &[region]);
            self.global_barrier(cmd, xfer, all_w);
            self.dev.end_command_buffer(cmd)?;
            self.dev.queue_submit(
                self.gfx_queue,
                &[vk::SubmitInfo::default().command_buffers(&[cmd]).wait_semaphores(&[self.sem_of]).wait_dst_stage_mask(&wait_stage)],
                self.fence,
            )?;
            self.fence_pending = true;
        }
        Ok(())
    }
}

impl Drop for NvOf {
    fn drop(&mut self) {
        unsafe {
            let _ = self.dev.device_wait_idle();
            (self.of.fp().destroy_optical_flow_session_nv)(self.dev.handle(), self.session, std::ptr::null());
            for img in [&self.inputs[0], &self.inputs[1], &self.flow_fwd, &self.flow_bwd] {
                self.dev.destroy_image_view(img.view, None);
                self.dev.destroy_image(img.image, None);
                self.dev.free_memory(img.memory, None);
            }
            self.dev.destroy_fence(self.fence, None);
            self.dev.destroy_semaphore(self.sem_in, None);
            self.dev.destroy_semaphore(self.sem_of, None);
            self.dev.destroy_command_pool(self.gfx_pool, None);
            self.dev.destroy_command_pool(self.of_pool, None);
        }
    }
}
