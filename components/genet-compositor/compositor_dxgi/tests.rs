/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::*;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct3D12::ID3D12Fence;
use windows::Win32::Graphics::Gdi::{ClientToScreen, GetDC, GetPixel, ReleaseDC};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetClassNameW, GetSystemMetrics,
    HWND_TOPMOST, IsWindowVisible, MSG, PM_REMOVE, PeekMessageW, SM_CXSCREEN, SM_CYSCREEN,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetProcessDPIAware, SetWindowPos,
    ShowWindow, TranslateMessage, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_POPUP,
    WindowFromPoint,
};
use windows::core::w;

struct TestWindow(HWND);

impl Drop for TestWindow {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0).expect("destroy test window") }
    }
}

fn read_pixel(hwnd: HWND, x: i32, y: i32) -> Option<[u8; 3]> {
    let mut pos = POINT { x, y };
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        assert!(ClientToScreen(hwnd, &mut pos).as_bool());
        if WindowFromPoint(pos) != hwnd {
            return None;
        }
        let dc = GetDC(None);
        let color = GetPixel(dc, pos.x, pos.y).0;
        ReleaseDC(None, dc);
        assert_ne!(color, u32::MAX, "screen read failed");
        Some([color as u8, (color >> 8) as u8, (color >> 16) as u8])
    }
}

fn expect_pixel(hwnd: HWND, x: i32, y: i32, expected: [u8; 3]) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let observed = read_pixel(hwnd, x, y);
        if observed.is_some_and(|rgb| rgb.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 3)) {
            return;
        }
        if Instant::now() >= deadline {
            let mut point = POINT { x, y };
            let mut class = [0u16; 128];
            unsafe {
                let _ = ClientToScreen(hwnd, &mut point);
                GetClassNameW(WindowFromPoint(point), &mut class);
            }
            panic!(
                "pixel ({x}, {y}): observed {observed:?}, expected {expected:?}, visible {}, top class {}",
                unsafe { IsWindowVisible(hwnd) }.as_bool(),
                String::from_utf16_lossy(&class).trim_end_matches(char::from(0))
            );
        }
        std::thread::sleep(Duration::from_millis(12));
    }
}

fn write_color(queue: &wgpu::Queue, texture: &Texture, [r, g, b]: [u8; 3]) {
    let size = texture.size();
    queue.write_texture(
        texture.as_image_copy(),
        &[r, g, b, 255].repeat((size.width * size.height) as usize),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.width * 4),
            rows_per_image: None,
        },
        size,
    );
}

fn master_texture(host: &HostWgpuContext, width: u32) -> Texture {
    host.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("DXGI test master"),
        size: wgpu::Extent3d {
            width,
            height: width,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

// Read DXGI's actual current buffer before Present can discard it. The probe
// creates its own wrapper and returns the resource to PRESENT before handoff.
fn check_gpu_copy(
    host: &HostWgpuContext,
    chain: &IDXGISwapChain3,
    source: &Texture,
    expected: [u8; 3],
) {
    WindowsDxgiBackend::copy_to_backbuffer(host, chain, source).expect("copy to current buffer");
    let size = source.size();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = unsafe {
        let resource = chain
            .GetBuffer::<ID3D12Resource>(chain.GetCurrentBackBufferIndex())
            .expect("DXGI current buffer");
        let raw = wgpu::hal::dx12::Device::texture_from_raw(
            resource,
            format,
            wgpu::TextureDimension::D2,
            size,
            1,
            1,
        );
        host.device.create_texture_from_hal::<wgpu::wgc::api::Dx12>(
            raw,
            &wgpu::TextureDescriptor {
                label: Some("DXGI pixel probe"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            },
            wgpu::TextureUses::PRESENT,
        )
    };
    let output = host.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("DXGI pixel readback"),
        size: 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = host.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &output,
            layout: wgpu::TexelCopyBufferLayout::default(),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    encoder.transition_resources(
        std::iter::empty(),
        std::iter::once(wgpu::TextureTransition {
            texture: &texture,
            selector: None,
            state: wgpu::TextureUses::PRESENT,
        }),
    );
    let index = host.queue.submit([encoder.finish()]);
    texture.destroy();
    let (send, recv) = std::sync::mpsc::sync_channel(1);
    output.slice(..).map_async(wgpu::MapMode::Read, move |res| {
        let _ = send.send(res);
    });
    host.device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(index),
            timeout: Some(Duration::from_secs(3)),
        })
        .expect("GPU readback");
    recv.try_recv()
        .expect("map callback")
        .expect("mapped output");
    assert_eq!(
        &output.slice(..).get_mapped_range().expect("pixel bytes")[..3],
        expected,
        "current DXGI backbuffer pixel"
    );
}

#[test]
#[ignore = "requires a Windows D3D12 composition device"]
fn dxgi_current_gpu_pixels_resize_and_shared_fence() {
    exercise_flips(false);
}

#[test]
#[ignore = "requires an interactive Windows desktop and D3D12"]
fn changing_master_child_resize_and_shared_fence_reach_the_display() {
    exercise_flips(true);
}

fn exercise_flips(visible: bool) {
    // Use one coordinate system for HWND placement, hit testing and GDI pixels.
    unsafe {
        let _ = SetProcessDPIAware();
    }
    let window = TestWindow(unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            w!("BUTTON"),
            w!("Genet DXGI pixel test"),
            WS_POPUP,
            200,
            200,
            80,
            80,
            None,
            None,
            None,
            None,
        )
        .expect("create test window")
    });
    if visible {
        unsafe {
            let _ = ShowWindow(window.0, SW_SHOWNOACTIVATE);
            SetWindowPos(
                window.0,
                Some(HWND_TOPMOST),
                GetSystemMetrics(SM_CXSCREEN) - 140,
                GetSystemMetrics(SM_CYSCREEN) - 190,
                80,
                80,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .expect("show test pixels");
        }
    }
    let host = pollster::block_on(async {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await
            .expect("D3D12 adapter");
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .expect("D3D12 device");
        HostWgpuContext::new(device, queue)
    });
    let mut backend = WindowsDxgiBackend::new(&host, window.0).expect("DXGI backend");
    let sync = backend.dx12_sync();
    let mut fence: Option<ID3D12Fence> = None;
    unsafe {
        host.device
            .as_hal::<wgpu::wgc::api::Dx12>()
            .expect("DX12 device")
            .raw_device()
            .OpenSharedHandle(sync.shared_handle(), &mut fence)
            .expect("open exported fence");
    }
    let fence = fence.expect("consumer fence");
    assert_eq!(sync.current_value(), 0);
    let _reservation = sync.advance();
    assert_eq!(
        sync.current_value(),
        0,
        "reservations are not queue signals"
    );

    let master = master_texture(&host, 80);
    // First resize the master chain to match the source before probing its buffers.
    write_color(&host.queue, &master, [0, 0, 0]);
    backend.present_master(&master).expect("size master chain");
    for color in [[255, 0, 0], [0, 0, 255], [0, 255, 0], [255, 0, 0]] {
        write_color(&host.queue, &master, color);
        if !visible {
            check_gpu_copy(&host, &backend.swapchain, &master, color);
        }
        backend.present_master(&master).expect("master flip");
        if visible {
            expect_pixel(window.0, 48, 48, color);
        }
    }
    let key = SurfaceKey(3);
    let child = backend
        .declare(key, &host, 24, 24, master.format())
        .expect("child");
    let transform = [1., 0., 0., 1., 8., 8.];
    for color in [[0, 255, 0], [0, 0, 255], [255, 255, 0]] {
        write_color(&host.queue, &child, color);
        if !visible {
            check_gpu_copy(&host, &backend.surfaces[&key].swapchain, &child, color);
        }
        backend
            .present_surface(key, transform, None, 1.)
            .expect("child flip");
        if visible {
            expect_pixel(window.0, 16, 16, color);
        }
        if visible {
            expect_pixel(window.0, 48, 48, [255, 0, 0]);
        }
    }

    for _ in 0..16 {
        backend.present_master(&master).expect("master under load");
        backend
            .present_surface(key, transform, None, 1.)
            .expect("child under load");
    }
    backend.destroy(key);
    let resized = master_texture(&host, 72);
    write_color(&host.queue, &resized, [0, 0, 255]);
    backend
        .present_master(&resized)
        .expect("resize after submitted copies");
    if visible {
        expect_pixel(window.0, 16, 16, [0, 0, 255]);
    }

    let child = backend
        .declare(key, &host, 32, 32, master.format())
        .expect("redeclared child");
    write_color(&host.queue, &child, [0, 255, 0]);
    backend
        .present_surface(key, transform, None, 1.)
        .expect("redeclared flip");
    if visible {
        expect_pixel(window.0, 16, 16, [0, 255, 0]);
    }
    if visible {
        expect_pixel(window.0, 48, 48, [0, 0, 255]);
    }
    let target = backend.dx12_sync().current_value();
    assert_eq!(
        target, 43,
        "one successful signal for each master and child copy, plus reservation"
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let completed = unsafe { fence.GetCompletedValue() };
        assert_ne!(completed, u64::MAX, "device removed");
        if completed >= target {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "exported fence stopped at {completed}, expected {target}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }

    if visible && let Some(path) = std::env::var_os("GENET_DXGI_TEST_CAPTURE") {
        // Capture only our own visible client region.
        let png = image::RgbImage::from_fn(64, 64, |x, y| {
            image::Rgb(read_pixel(window.0, x as i32, y as i32).expect("test region visible"))
        });
        png.save(path).expect("save test-window capture");
    }
}
