// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! GPU Canvas 2D bitmaps: parity with the CPU surface through demotion,
//! and device loss (R4, R11).
#![cfg(feature = "native-canvas2d")]

use genet_canvas2d::{CanvasBackendPolicy, Context2d, SurfaceFactory, make_surface};
use genet_fonts::FontSet;
use genet_render_host::RenderCore;
use genet_render_host::canvas2d::{Canvas2dGpuHost, Canvas2dGpuSlot};

fn host() -> Option<Canvas2dGpuHost> {
    let core = RenderCore::boot(Default::default())
        .map_err(|error| eprintln!("skipping: no GPU ({error})"))
        .ok()?;
    Some(Canvas2dGpuHost::new(
        core.device().clone(),
        core.queue().clone(),
    ))
}

fn draw(ctx: &mut Context2d) {
    ctx.set_style_color(false, "red");
    ctx.fill_rect(0.0, 0.0, 64.0, 32.0);
    ctx.clear_rect(0.0, 0.0, 8.0, 8.0);
    ctx.set_composite("multiply");
    ctx.set_style_color(false, "rgba(0, 128, 255, 0.5)");
    ctx.fill_rect(16.0, 8.0, 32.0, 16.0);
    ctx.set_composite("copy");
    ctx.set_style_color(false, "#0f0");
    ctx.fill_rect(40.0, 20.0, 8.0, 8.0);
}

#[test]
fn gpu_canvas_matches_cpu_and_demotes_on_read() {
    let Some(host) = host() else { return };
    let mut gpu = Context2d::new(host.gpu(64, 32), FontSet::without_system_fonts(), false);
    let cpu_surface = make_surface(CanvasBackendPolicy::ForceCpu, None, 64, 32);
    let mut cpu = Context2d::new(cpu_surface, FontSet::without_system_fonts(), false);
    assert!(gpu.texture_key().is_some());
    draw(&mut gpu);
    draw(&mut cpu);
    let (a, b) = (
        gpu.get_image_data([0, 0, 64, 32]),
        cpu.get_image_data([0, 0, 64, 32]),
    );
    let diff = a
        .iter()
        .zip(&b)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0);
    assert!(diff <= 2, "max channel diff {diff}");
    // The read moved the bitmap to the CPU, once, and dropped the GPU canvas.
    assert_eq!((gpu.texture_key(), gpu.demotions), (None, 1));
    assert_eq!(host.live_canvases(), 0);
    assert_eq!(host.sync_waits(), 1, "one wait: the demotion");
    let _ = gpu.get_image_data([0, 0, 1, 1]);
    assert_eq!(gpu.demotions, 1);
}

#[test]
fn device_loss_drops_pixels_until_restored() {
    let Some(host) = host() else { return };
    let slot = Canvas2dGpuSlot::new(host.clone());
    let mut ctx = Context2d::new(slot.gpu(16, 16), FontSet::without_system_fonts(), false);
    ctx.set_style_color(false, "red");
    ctx.fill_rect(0.0, 0.0, 16.0, 16.0);
    ctx.flush();
    slot.lose();
    assert!(ctx.lost());
    assert!(slot.gpu(16, 16).is_none(), "no new GPU canvases while lost");
    // Drawing while lost is dropped; reads are transparent black and stay
    // on the lost surface.
    ctx.fill_rect(0.0, 0.0, 16.0, 16.0);
    assert!(ctx.get_image_data([0, 0, 16, 16]).iter().all(|&b| b == 0));
    assert_eq!(ctx.demotions, 0);
    slot.restore(Canvas2dGpuHost::new(
        host.device().clone(),
        host.queue().clone(),
    ));
    ctx.replace_surface(slot.gpu(16, 16));
    assert!(!ctx.lost());
    // A new bitmap resets drawing state: the fill style is black again.
    ctx.set_style_color(false, "red");
    ctx.fill_rect(0.0, 0.0, 16.0, 16.0);
    assert_eq!(&ctx.get_image_data([4, 4, 1, 1])[..], &[255, 0, 0, 255]);
}
