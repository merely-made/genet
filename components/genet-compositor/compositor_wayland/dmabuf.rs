#![allow(unsafe_op_in_unsafe_fn)]

use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex};

use ash::vk;
use smallvec::SmallVec;
use wayland_client::protocol::wl_buffer::WlBuffer;

use crate::compositor_wayland::errors::BackendError;
use crate::interop::HostWgpuContext;

#[derive(Clone, Copy, Debug)]
pub struct PlaneLayout {
    pub offset: u64,
    pub pitch: u64,
}

pub const DRM_FORMAT_ABGR8888: u32 = u32::from_le_bytes(*b"AB24");
pub const DRM_FORMAT_MOD_LINEAR: u64 = 0;

pub struct ExportableImage {
    vk_device: ash::Device,
    vk_image: vk::Image,
    vk_memory: vk::DeviceMemory,
    pub dmabuf_fd: OwnedFd,
    pub width: u32,
    pub height: u32,
    pub drm_format: u32,
    pub drm_modifier: u64,
    pub planes: SmallVec<[PlaneLayout; 1]>,
    pub wgpu_texture: wgpu::Texture,
}

impl ExportableImage {
    pub fn new(
        host: &HostWgpuContext,
        width: u32,
        height: u32,
        drm_modifier: u64,
    ) -> Result<Self, BackendError> {
        let (vk_device, vk_image, vk_memory, dmabuf_fd, planes) = unsafe {
            let hal_device = host
                .device
                .as_hal::<wgpu::wgc::api::Vulkan>()
                .ok_or_else(|| BackendError::Dmabuf("wgpu-hal Vulkan device unavailable".into()))?;
            let vk_device = hal_device.raw_device().clone();
            let vk_instance = hal_device.shared_instance().raw_instance().clone();
            let vk_phys = hal_device.raw_physical_device();
            drop(hal_device);

            let external_memory_fd =
                ash::khr::external_memory_fd::Device::new(&vk_instance, &vk_device);
            let image_drm_modifier =
                ash::ext::image_drm_format_modifier::Device::new(&vk_instance, &vk_device);

            let modifier_list = [drm_modifier];
            let mut modifier_info = vk::ImageDrmFormatModifierListCreateInfoEXT::default()
                .drm_format_modifiers(&modifier_list);
            let mut external_info = vk::ExternalMemoryImageCreateInfo::default()
                .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
            let image_create_info = vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(vk::Format::R8G8B8A8_UNORM)
                .extent(vk::Extent3D {
                    width,
                    height,
                    depth: 1,
                })
                .mip_levels(1)
                .array_layers(1)
                .samples(vk::SampleCountFlags::TYPE_1)
                .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
                .usage(
                    vk::ImageUsageFlags::TRANSFER_DST
                        | vk::ImageUsageFlags::SAMPLED
                        | vk::ImageUsageFlags::COLOR_ATTACHMENT,
                )
                .sharing_mode(vk::SharingMode::EXCLUSIVE)
                .initial_layout(vk::ImageLayout::UNDEFINED)
                .push_next(&mut external_info)
                .push_next(&mut modifier_info);

            let vk_image = vk_device
                .create_image(&image_create_info, None)
                .map_err(|e| BackendError::Dmabuf(format!("create_image: {e}")))?;

            let mem_req = vk_device.get_image_memory_requirements(vk_image);
            let mem_props = vk_instance.get_physical_device_memory_properties(vk_phys);
            let mem_type_index = pick_memory_type(
                &mem_props,
                mem_req.memory_type_bits,
                vk::MemoryPropertyFlags::DEVICE_LOCAL,
            )
            .ok_or_else(|| {
                vk_device.destroy_image(vk_image, None);
                BackendError::Dmabuf("no compatible memory type".into())
            })?;

            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(vk_image);
            let mut export_info = vk::ExportMemoryAllocateInfo::default()
                .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
            let alloc_info = vk::MemoryAllocateInfo::default()
                .allocation_size(mem_req.size)
                .memory_type_index(mem_type_index)
                .push_next(&mut dedicated)
                .push_next(&mut export_info);

            let vk_memory = vk_device.allocate_memory(&alloc_info, None).map_err(|e| {
                vk_device.destroy_image(vk_image, None);
                BackendError::Dmabuf(format!("allocate_memory: {e}"))
            })?;

            vk_device
                .bind_image_memory(vk_image, vk_memory, 0)
                .map_err(|e| {
                    vk_device.free_memory(vk_memory, None);
                    vk_device.destroy_image(vk_image, None);
                    BackendError::Dmabuf(format!("bind_image_memory: {e}"))
                })?;

            let get_fd_info = vk::MemoryGetFdInfoKHR::default()
                .memory(vk_memory)
                .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
            let raw_fd = external_memory_fd
                .get_memory_fd(&get_fd_info)
                .map_err(|e| {
                    vk_device.free_memory(vk_memory, None);
                    vk_device.destroy_image(vk_image, None);
                    BackendError::Dmabuf(format!("get_memory_fd: {e}"))
                })?;
            use std::os::fd::FromRawFd;
            let dmabuf_fd = OwnedFd::from_raw_fd(raw_fd);

            let mut mod_props = vk::ImageDrmFormatModifierPropertiesEXT::default();
            image_drm_modifier
                .get_image_drm_format_modifier_properties(vk_image, &mut mod_props)
                .map_err(|e| {
                    vk_device.free_memory(vk_memory, None);
                    vk_device.destroy_image(vk_image, None);
                    BackendError::Dmabuf(format!("get_image_drm_format_modifier_properties: {e}"))
                })?;

            let aspect = vk::ImageAspectFlags::MEMORY_PLANE_0_EXT;
            let subresource = vk::ImageSubresource::default()
                .aspect_mask(aspect)
                .mip_level(0)
                .array_layer(0);
            let layout = vk_device.get_image_subresource_layout(vk_image, subresource);
            let planes = SmallVec::from_slice(&[PlaneLayout {
                offset: layout.offset,
                pitch: layout.row_pitch,
            }]);

            (vk_device, vk_image, vk_memory, dmabuf_fd, planes)
        };

        let wgpu_texture =
            wrap_vk_image_as_wgpu(host, &vk_device, vk_image, vk_memory, width, height)?;

        Ok(Self {
            vk_device,
            vk_image: vk::Image::null(),
            vk_memory: vk::DeviceMemory::null(),
            dmabuf_fd,
            width,
            height,
            drm_format: DRM_FORMAT_ABGR8888,
            drm_modifier,
            planes,
            wgpu_texture,
        })
    }
}

impl Drop for ExportableImage {
    fn drop(&mut self) {
        unsafe {
            if self.vk_image != vk::Image::null() {
                self.vk_device.destroy_image(self.vk_image, None);
            }
            if self.vk_memory != vk::DeviceMemory::null() {
                self.vk_device.free_memory(self.vk_memory, None);
            }
        }
    }
}

fn pick_memory_type(
    props: &vk::PhysicalDeviceMemoryProperties,
    type_bits: u32,
    required: vk::MemoryPropertyFlags,
) -> Option<u32> {
    for i in 0..props.memory_type_count {
        let suitable = type_bits & (1 << i) != 0;
        let flags = props.memory_types[i as usize].property_flags;
        if suitable && flags.contains(required) {
            return Some(i);
        }
    }
    None
}

fn wrap_vk_image_as_wgpu(
    host: &HostWgpuContext,
    vk_device: &ash::Device,
    vk_image: vk::Image,
    vk_memory: vk::DeviceMemory,
    width: u32,
    height: u32,
) -> Result<wgpu::Texture, BackendError> {
    let device_for_drop = vk_device.clone();
    let drop_image = vk_image;
    let drop_memory = vk_memory;
    let drop_callback: wgpu::hal::DropCallback = Box::new(move || unsafe {
        device_for_drop.destroy_image(drop_image, None);
        device_for_drop.free_memory(drop_memory, None);
    });

    let hal_descriptor = wgpu::hal::TextureDescriptor {
        label: Some("ExportableImage dmabuf"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUses::COPY_DST
            | wgpu::TextureUses::RESOURCE
            | wgpu::TextureUses::COLOR_TARGET,
        memory_flags: wgpu::hal::MemoryFlags::empty(),
        view_formats: vec![],
    };

    let wgpu_texture = unsafe {
        let hal_device = host
            .device
            .as_hal::<wgpu::wgc::api::Vulkan>()
            .ok_or_else(|| BackendError::Dmabuf("wgpu-hal Vulkan device unavailable".into()))?;
        let hal_texture = hal_device.texture_from_raw(
            vk_image,
            &hal_descriptor,
            Some(drop_callback),
            wgpu::hal::vulkan::TextureMemory::External,
        );
        drop(hal_device);

        host.device
            .create_texture_from_hal::<wgpu::wgc::api::Vulkan>(
                hal_texture,
                &wgpu::TextureDescriptor {
                    label: Some("ExportableImage dmabuf"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::COPY_DST
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                },
                wgpu::TextureUses::UNINITIALIZED,
            )
    };

    Ok(wgpu_texture)
}

pub type WaylandAdvertised = Vec<(u32, u64)>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChosenModifier {
    pub drm_format: u32,
    pub drm_modifier: u64,
}

pub struct ModifierTable {
    advertised: WaylandAdvertised,
    vulkan_importable: Vec<u64>,
}

impl ModifierTable {
    pub fn new(
        host: &HostWgpuContext,
        advertised: WaylandAdvertised,
    ) -> Result<Self, BackendError> {
        let vulkan_importable = unsafe {
            let hal_device = host
                .device
                .as_hal::<wgpu::wgc::api::Vulkan>()
                .ok_or_else(|| BackendError::Dmabuf("wgpu-hal Vulkan device unavailable".into()))?;
            let vk_instance = hal_device.shared_instance().raw_instance().clone();
            let vk_phys = hal_device.raw_physical_device();
            drop(hal_device);

            query_importable_modifiers(&vk_instance, vk_phys)
        };

        Ok(Self {
            advertised,
            vulkan_importable,
        })
    }

    pub fn choose(&self) -> Result<ChosenModifier, BackendError> {
        let vk_linear = self.vulkan_importable.contains(&DRM_FORMAT_MOD_LINEAR);
        if !vk_linear {
            return Err(BackendError::NoCompatibleFormat);
        }
        log::info!(
            "[ModifierTable] vk_importable={} wayland_advertised={} entries; \
             v1 picker hard-codes LINEAR",
            self.vulkan_importable.len(),
            self.advertised.len(),
        );
        Ok(ChosenModifier {
            drm_format: DRM_FORMAT_ABGR8888,
            drm_modifier: DRM_FORMAT_MOD_LINEAR,
        })
    }
}

unsafe fn query_importable_modifiers(
    instance: &ash::Instance,
    phys: vk::PhysicalDevice,
) -> Vec<u64> {
    let mut count_props = vk::DrmFormatModifierPropertiesListEXT::default();
    let mut fmt_props2 = vk::FormatProperties2::default().push_next(&mut count_props);
    instance.get_physical_device_format_properties2(
        phys,
        vk::Format::R8G8B8A8_UNORM,
        &mut fmt_props2,
    );

    let n = count_props.drm_format_modifier_count as usize;
    if n == 0 {
        return Vec::new();
    }
    let mut buf: Vec<vk::DrmFormatModifierPropertiesEXT> =
        vec![vk::DrmFormatModifierPropertiesEXT::default(); n];
    let mut filled_props =
        vk::DrmFormatModifierPropertiesListEXT::default().drm_format_modifier_properties(&mut buf);
    let mut fmt_props2 = vk::FormatProperties2::default().push_next(&mut filled_props);
    instance.get_physical_device_format_properties2(
        phys,
        vk::Format::R8G8B8A8_UNORM,
        &mut fmt_props2,
    );

    buf.into_iter().map(|p| p.drm_format_modifier).collect()
}

#[derive(Clone, Debug)]
pub struct BufferSlotUserData {
    pub surface_id: u64,
    pub slot_index: u8,
    pub in_flight: Arc<Mutex<bool>>,
}

pub struct SurfaceBufferPool {
    pub width: u32,
    pub height: u32,
    pub chosen: ChosenModifier,
    pub slots: [BufferSlot; 2],
}

pub struct BufferSlot {
    pub image: ExportableImage,
    pub wl_buffer: WlBuffer,
    pub in_flight: Arc<Mutex<bool>>,
}

impl SurfaceBufferPool {
    pub fn acquire(&mut self) -> Option<usize> {
        acquire_slot(self.slots.iter().map(|slot| slot.in_flight.as_ref()))
    }
}

fn acquire_slot<'a>(mut slots: impl Iterator<Item = &'a Mutex<bool>>) -> Option<usize> {
    slots.position(|flag| {
        let mut in_flight = flag.lock().expect("in_flight mutex");
        !std::mem::replace(&mut *in_flight, true)
    })
}

impl Drop for SurfaceBufferPool {
    fn drop(&mut self) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_table(advertised: WaylandAdvertised, vulkan_importable: Vec<u64>) -> ModifierTable {
        ModifierTable {
            advertised,
            vulkan_importable,
        }
    }

    #[test]
    fn choose_picks_linear_when_both_advertise_it() {
        let t = fake_table(
            vec![(DRM_FORMAT_ABGR8888, DRM_FORMAT_MOD_LINEAR)],
            vec![DRM_FORMAT_MOD_LINEAR],
        );
        assert_eq!(
            t.choose().unwrap(),
            ChosenModifier {
                drm_format: DRM_FORMAT_ABGR8888,
                drm_modifier: DRM_FORMAT_MOD_LINEAR,
            }
        );
    }

    #[test]
    fn choose_errors_when_vulkan_lacks_linear() {
        let t = fake_table(
            vec![(DRM_FORMAT_ABGR8888, DRM_FORMAT_MOD_LINEAR)],
            vec![0xFFFF_FFFF_FFFF_0001],
        );
        assert!(matches!(t.choose(), Err(BackendError::NoCompatibleFormat)));
    }

    #[test]
    fn choose_succeeds_with_only_vulkan_linear_even_if_wayland_has_nothing() {
        let t = fake_table(vec![], vec![DRM_FORMAT_MOD_LINEAR]);
        assert_eq!(
            t.choose().unwrap(),
            ChosenModifier {
                drm_format: DRM_FORMAT_ABGR8888,
                drm_modifier: DRM_FORMAT_MOD_LINEAR,
            }
        );
    }

    #[test]
    fn busy_pool_returns_immediately_and_resumes_after_release() {
        let in_flight_a = Arc::new(Mutex::new(false));
        let in_flight_b = Arc::new(Mutex::new(false));
        let flags = [&*in_flight_a, &*in_flight_b];
        assert_eq!(acquire_slot(flags.into_iter()), Some(0));
        assert_eq!(acquire_slot(flags.into_iter()), Some(1));
        assert_eq!(acquire_slot(flags.into_iter()), None);
        *in_flight_a.lock().unwrap() = false;
        assert_eq!(acquire_slot(flags.into_iter()), Some(0));
    }
}
