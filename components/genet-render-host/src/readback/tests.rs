use crate::RenderCore;
use netrender::NetrenderOptions;
use std::sync::mpsc;
use std::time::Duration;

#[test]
fn a_readback_waits_for_a_callback_that_another_thread_has_taken_along() {
    let core = RenderCore::boot(NetrenderOptions {
        tile_cache_size: Some(4),
        ..Default::default()
    })
    .expect("a graphics adapter");
    let texture = core.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("a texture to read back"),
        size: wgpu::Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let slow = core.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("a buffer whose callback takes its time"),
        size: 4,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut pending = core.start_rgba8_readback(&texture, 4, 4).unwrap();
    let (tell, called) = mpsc::channel();
    slow.slice(..).map_async(wgpu::MapMode::Read, move |_| {
        tell.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(200));
    });
    let device = core.device().clone();
    let other = std::thread::spawn(move || device.poll(wgpu::PollType::wait_indefinitely()));
    called.recv().unwrap();
    let frame = pending.wait_for_completion();
    other.join().unwrap().unwrap();
    assert_eq!(frame.map(|frame| frame.rgba.len()), Ok(64));
}
