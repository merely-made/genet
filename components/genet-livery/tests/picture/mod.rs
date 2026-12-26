use genet_livery::{Device, InteractionStates, StyleSet, emit_paint_list, layout, resolve_styles};
use genet_static_dom::StaticDocument;
use netrender::vello_backends::{CpuSession, SparseResourceLimits};
use paint_list_api::DeviceIntSize;
use paint_list_render::translate_paint_list;

pub const SIDE: u32 = 120;
pub const RED: [u8; 4] = [255, 0, 0, 255];
pub const BLUE: [u8; 4] = [0, 0, 255, 255];
pub const WHITE: [u8; 4] = [255, 255, 255, 255];

pub fn painted(body: &str, css: &str) -> genet_livery::LiveryPaintList {
    let document = StaticDocument::parse(&format!("<html><body>{body}</body></html>"));
    let side = SIDE as f32;
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&["html { background: white; } body { margin: 0; }", css]),
        &Device::screen(side, side),
        &InteractionStates::default(),
    );
    let fragments = layout(&document, &styles, side, side).expect("layout");
    let size = DeviceIntSize::new(SIDE as i32, SIDE as i32);
    emit_paint_list(&document, &styles, &fragments, size, 1)
}

pub struct Picture(Vec<u8>);

impl Picture {
    pub fn of(list: &genet_livery::LiveryPaintList) -> Self {
        let scene = translate_paint_list(list).expect("a scene");
        let mut cpu = CpuSession::new(SparseResourceLimits::default());
        Self(
            cpu.render(&scene)
                .expect("a picture")
                .data_as_u8_slice()
                .to_vec(),
        )
    }

    pub fn drawn(body: &str, css: &str) -> Self {
        Self::of(&painted(body, css))
    }

    pub fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let start = ((y * SIDE + x) * 4) as usize;
        self.0[start..start + 4].try_into().unwrap()
    }

    pub fn row(&self, y: u32) -> Vec<([u8; 4], u32)> {
        let mut runs: Vec<([u8; 4], u32)> = Vec::new();
        for x in 0..SIDE {
            let color = self.at(x, y);
            match runs.last_mut() {
                Some((last, length)) if *last == color => *length += 1,
                _ => runs.push((color, 1)),
            }
        }
        runs
    }
}
