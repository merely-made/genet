// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Canvas 2D device loss (R4): `contextlost`, the cancel that keeps a
//! context lost, and `contextrestored`, over a stand-in GPU surface.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use netrender::vello_backends::surface::{CpuSurface, SurfaceBatch, SurfaceError, SurfaceReport};
use script_engine_api::ScriptEngine;
use script_runtime_api::{
    CanvasBackendPolicy, CanvasSurface, NoScriptLoader, Runtime, SurfaceFactory,
};

/// A CPU surface that claims a texture and shares one device-lost flag.
struct Stand {
    inner: CpuSurface,
    lost: Arc<AtomicBool>,
}

impl CanvasSurface for Stand {
    fn size(&self) -> (u32, u32) {
        self.inner.size()
    }
    fn generation(&self) -> u64 {
        self.inner.generation()
    }
    fn apply(&mut self, batch: &SurfaceBatch) -> Result<SurfaceReport, SurfaceError> {
        self.inner.apply(batch)
    }
    fn read(&self, region: [u32; 4], out: &mut [u8]) -> Result<(), SurfaceError> {
        self.inner.read(region, out)
    }
    fn write(&mut self, region: [u32; 4], pixels: &[u8]) -> Result<(), SurfaceError> {
        self.inner.write(region, pixels)
    }
    fn clear(&mut self) {
        self.inner.clear();
    }
    fn texture_key(&self) -> Option<u64> {
        Some(1)
    }
    fn lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }
}

struct Device(Arc<AtomicBool>);

impl SurfaceFactory for Device {
    fn gpu(&self, width: u32, height: u32) -> Option<Box<dyn CanvasSurface>> {
        if self.0.load(Ordering::Relaxed) {
            return None;
        }
        // The stand-in device recovers in place: one flag for all its
        // canvases, which the registry reads only while a context is live.
        Some(Box::new(Stand {
            inner: CpuSurface::new(width, height).ok()?,
            lost: Arc::clone(&self.0),
        }))
    }
}

fn check<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) {
    let value = rt.eval(source).expect(source);
    assert_eq!(rt.value_to_string(&value).unwrap(), "true", "{source}");
}

fn loss<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.parse_document_interleaved("<body></body>", &NoScriptLoader);
    let lost = Arc::new(AtomicBool::new(false));
    rt.host().borrow_mut().set_canvas_backend(
        CanvasBackendPolicy::PreferGpu,
        Some(Arc::new(Device(Arc::clone(&lost)))),
    );
    rt.eval(
        "var log = [];
         function watch(c, name, cancel) {
           c.addEventListener('contextlost', function(e) { log.push(name + ':lost:' + e.cancelable); if (cancel) e.preventDefault(); });
           c.addEventListener('contextrestored', function() { log.push(name + ':restored'); });
           var x = c.getContext('2d'); x.fillStyle = 'red'; x.fillRect(0, 0, 10, 10); return x;
         }
         var a = watch(document.createElement('canvas'), 'a', false);
         var b = watch(document.createElement('canvas'), 'b', true);",
    )
    .unwrap();
    assert_eq!(rt.pump_canvas_loss(), 0);
    lost.store(true, Ordering::Relaxed);
    assert_eq!(rt.pump_canvas_loss(), 2);
    check(
        &mut rt,
        "log.sort().join() === 'a:lost:true,b:lost:true' && a.isContextLost() && b.isContextLost()",
    );
    // State was reset with the bitmap.
    check(&mut rt, "a.fillStyle === '#000000'");
    // Restoration waits for the device.
    assert_eq!(rt.pump_canvas_loss(), 0);
    lost.store(false, Ordering::Relaxed);
    assert_eq!(rt.pump_canvas_loss(), 1);
    check(
        &mut rt,
        "log.slice(2).join() === 'a:restored' && !a.isContextLost() && b.isContextLost()",
    );
}

macro_rules! both { ($($f:ident => ($b:ident,$n:ident)),*) => { $(
    #[test] fn $b() { $f::<script_engine_boa::BoaEngine>(); }
    #[cfg(target_pointer_width="64")] #[test] fn $n() { $f::<script_engine_nova::NovaEngine>(); }
)* }; }
both! { loss => (loss_boa, loss_nova) }
