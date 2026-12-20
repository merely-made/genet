use genet_livery::{Device, InteractionStates, StyleSet, emit_paint_list, layout, resolve_styles};
use genet_static_dom::StaticDocument;
use paint_list_api::{DeviceIntSize, PaintCmd, PaintEnvelope};

const WIDTH: f32 = 320.0;
const HEIGHT: f32 = 240.0;

fn render(html: &str, css: &str, generation: u64) -> PaintEnvelope {
    let document = StaticDocument::parse(html);
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&[css]),
        &Device::screen(WIDTH, HEIGHT),
        &InteractionStates::default(),
    );
    let fragments = layout(&document, &styles, WIDTH, HEIGHT).unwrap();
    let list = emit_paint_list(
        &document,
        &styles,
        &fragments,
        DeviceIntSize::new(WIDTH as i32, HEIGHT as i32),
        generation,
    );
    PaintEnvelope::from_list(&list)
}

fn kind(cmd: &PaintCmd) -> &'static str {
    match cmd {
        PaintCmd::PushClip(_) => "PushClip",
        PaintCmd::PopClip => "PopClip",
        PaintCmd::PushTransform(_) => "PushTransform",
        PaintCmd::PopTransform => "PopTransform",
        PaintCmd::PushLayer(_) => "PushLayer",
        PaintCmd::PopLayer => "PopLayer",
        PaintCmd::DrawRect(_) => "DrawRect",
        PaintCmd::DrawStroke(_) => "DrawStroke",
        PaintCmd::DrawLine(_) => "DrawLine",
        PaintCmd::DrawPath(_) => "DrawPath",
        PaintCmd::DrawBorder(_) => "DrawBorder",
        PaintCmd::DrawLinearGradient(_) => "DrawLinearGradient",
        PaintCmd::DrawRadialGradient(_) => "DrawRadialGradient",
        PaintCmd::DrawConicGradient(_) => "DrawConicGradient",
        PaintCmd::DrawText(_) => "DrawText",
        PaintCmd::DrawImage(_) => "DrawImage",
        PaintCmd::DrawRepeatingImage(_) => "DrawRepeatingImage",
        PaintCmd::DrawExternalTexture(_) => "DrawExternalTexture",
        PaintCmd::DrawShadow(_) => "DrawShadow",
        PaintCmd::DrawBackdropBlur(_) => "DrawBackdropBlur",
        PaintCmd::PushShadow(_) => "PushShadow",
        PaintCmd::PopAllShadows => "PopAllShadows",
        PaintCmd::HitTest(_) => "HitTest",
        PaintCmd::PlaceRetainedFragment(_) => "PlaceRetainedFragment(NOT-SELF-CONTAINED)",
    }
}

fn histogram(envelope: &PaintEnvelope) -> Vec<(&'static str, usize)> {
    let mut counts: Vec<(&'static str, usize)> = Vec::new();
    for cmd in &envelope.commands {
        let k = kind(cmd);
        match counts.iter_mut().find(|(name, _)| *name == k) {
            Some((_, n)) => *n += 1,
            None => counts.push((k, 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    counts
}

const ARTICLE_HTML: &str = r#"<html><body>
<div class="card">
  <h1>Paint lists</h1>
  <p>A renderer that ingests display lists should be tested with display
  lists someone else produced.</p>
  <p class="note">Captured through Livery, Taffy and Parley.</p>
</div>
</body></html>"#;

const ARTICLE_CSS: &str = r#"
body { background: #f4f4f7; margin: 8px; font-family: sans-serif; }
.card {
  background: #ffffff;
  border: 2px solid #3355aa;
  border-radius: 8px;
  padding: 12px;
}
h1 { font-size: 20px; color: #14203a; margin: 0 0 8px 0; }
p { font-size: 12px; color: #3a3a44; margin: 0 0 6px 0; }
.note {
  font-size: 10px;
  color: #6a6a78;
  border-top: 1px dashed #ccccd8;
  padding-top: 6px;
}
"#;

const NESTED_HTML: &str = r#"<html><body>
<div class="outer">
  <div class="row"><span>alpha</span></div>
  <div class="row wide"><span>beta</span></div>
  <div class="row"><span>gamma</span></div>
</div>
</body></html>"#;

const NESTED_CSS: &str = r#"
body { background: #101018; margin: 0; }
.outer {
  margin: 10px;
  padding: 6px;
  background: #1c1c28;
  border-left: 4px solid #cc4466;
  border-bottom: 1px solid #444458;
  overflow: hidden;
  height: 120px;
}
.row {
  background: #262636;
  border-radius: 3px;
  margin-bottom: 4px;
  padding: 4px 6px;
  height: 18px;
}
.wide { background: #303048; border: 1px solid #5a5a7a; }
span { font-size: 11px; color: #d8d8e4; }
"#;

fn elide_payloads(envelope: &mut PaintEnvelope) -> (usize, usize) {
    let mut before = 0;
    for font in &mut envelope.fonts {
        before += font.data.len();
        font.data = std::sync::Arc::new(b"<elided font payload>".to_vec());
    }
    for image in &mut envelope.images {
        before += image.data.len();
        image.width = 1;
        image.height = 1;
        image.data = vec![0, 0, 0, 0].into();
    }
    let after = envelope.fonts.iter().map(|f| f.data.len()).sum::<usize>()
        + envelope.images.iter().map(|i| i.data.len()).sum::<usize>();
    (before, after)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(out_dir) = args.next() else {
        eprintln!("usage: capture_paint_corpus <out-dir> [--keep-payloads]");
        std::process::exit(2);
    };
    let keep_payloads = args.any(|a| a == "--keep-payloads");
    let out_dir = std::path::PathBuf::from(out_dir);
    std::fs::create_dir_all(&out_dir).expect("create out dir");

    let pages: Vec<(&str, PaintEnvelope)> = vec![
        ("livery_article_card", render(ARTICLE_HTML, ARTICLE_CSS, 1)),
        ("livery_nested_rows", render(NESTED_HTML, NESTED_CSS, 2)),
    ];

    for (name, mut envelope) in pages {
        let elided = if keep_payloads {
            None
        } else {
            Some(elide_payloads(&mut envelope))
        };

        let bytes = postcard::to_allocvec(&envelope).expect("encode envelope");
        let path = out_dir.join(format!("{name}.paintlist"));
        std::fs::write(&path, &bytes).expect("write fixture");

        println!(
            "{name}.paintlist  {} commands, {} fonts, {} images, {} bytes",
            envelope.commands.len(),
            envelope.fonts.len(),
            envelope.images.len(),
            bytes.len()
        );
        if let Some((before, after)) = elided {
            println!("    payloads elided: {before} -> {after} bytes");
        }
        for (kind, n) in histogram(&envelope) {
            println!("    {n:>4}  {kind}");
        }
    }
}
