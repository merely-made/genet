/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::*;

pub(super) fn make_device() -> (wgpu::Device, wgpu::Queue) {
    // Match the shared render host. Creating and dropping a Vulkan device
    // per test races the Windows driver under the default parallel harness.
    // Contexts remain independent; non-default feature/limit tests opt out.
    static DEVICE: std::sync::OnceLock<(wgpu::Device, wgpu::Queue)> = std::sync::OnceLock::new();
    DEVICE
        .get_or_init(|| make_device_with_features(wgpu::Features::empty()))
        .clone()
}

pub(super) fn make_device_with_features(requested: wgpu::Features) -> (wgpu::Device, wgpu::Queue) {
    make_device_with_limits(requested, wgpu::Limits::downlevel_defaults())
}

pub(super) fn make_device_with_limits(
    requested: wgpu::Features,
    limits: wgpu::Limits,
) -> (wgpu::Device, wgpu::Queue) {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        force_fallback_adapter: false,
        compatible_surface: None,
        // Test device: report the adapter's real limits, not wgpu 30's
        // privacy buckets.
        apply_limit_buckets: false,
    }))
    .expect("wgpu adapter");
    let info = adapter.get_info();
    eprintln!(
        "webgl-wgpu test adapter: {} (vendor {}, device {}, {:?}, {:?})",
        info.name, info.vendor, info.device, info.device_type, info.backend
    );
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("webgl-wgpu test device"),
        required_features: adapter.features() & requested,
        required_limits: limits,
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        trace: wgpu::Trace::Off,
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
    }))
    .expect("wgpu device")
}

pub(super) fn make_context(width: u32, height: u32) -> WebGlContext {
    let (device, queue) = make_device();
    WebGlContext::from_wgpu_handles(device, queue, WebGlCanvasDescriptor::new(width, height))
        .expect("context")
}

pub(super) fn make_context_with_depth(width: u32, height: u32) -> WebGlContext {
    let (device, queue) = make_device();
    WebGlContext::from_wgpu_handles(
        device,
        queue,
        WebGlCanvasDescriptor::new(width, height).with_depth(true),
    )
    .expect("context with depth")
}
