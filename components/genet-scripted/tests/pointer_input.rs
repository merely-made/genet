#![cfg(feature = "livery")]
//! A mouse over whole pages with scripts, against Chrome 159. The pages in `fixtures/pointer`
//! write down every event. The text beside each page holds the steps of the mouse, after `>`, and
//! what the page wrote in Chrome after each step.

use genet_document_resources::{ResourceResponse, ResourceResponseSnapshot};
use genet_scripted::{
    FormKeyModifiers, LiveryScriptedDocument, PointerAction, PointerButton, PointerInput,
    ScriptedDocumentOptions,
};
use script_engine_api::ScriptEngine;

struct Page<E: ScriptEngine> {
    document: LiveryScriptedDocument<E>,
    place: (f64, f64),
    modifiers: FormKeyModifiers,
    now_ms: f64,
    lines_read: usize,
}

impl<E: ScriptEngine> Page<E> {
    fn open(html: &str) -> Self {
        let mut files = ResourceResponseSnapshot::default();
        for (name, text) in [
            ("log.js", include_str!("fixtures/pointer/log.js")),
            ("typed.js", include_str!("fixtures/pointer/typed.js")),
        ] {
            let url = format!("https://example.test/{name}");
            let file = ResourceResponse::new(&url, text.as_bytes().to_vec());
            files.insert(&url, file.with_content_type("text/javascript"));
        }
        let mut document = LiveryScriptedDocument::<E>::from_body_with_options(
            html,
            files,
            "https://example.test/page.html",
            ScriptedDocumentOptions::default(),
        )
        .expect("load the page");
        document.set_pointer_settings(genet_scripted::PointerSettings {
            menu_after_release: false,
            ..Default::default()
        });
        document.frame(800, 600);
        let mut page = Self {
            document,
            place: (0.0, 0.0),
            modifiers: FormKeyModifiers::default(),
            now_ms: 0.0,
            lines_read: 0,
        };
        page.turn();
        page.document.place_mouse(page.place);
        page.turn();
        page
    }

    fn turn(&mut self) {
        for _ in 0..3 {
            self.now_ms += 16.0;
            self.document.pump(self.now_ms);
            self.document.frame(800, 600);
        }
    }

    fn lines(&mut self) -> Vec<String> {
        let mut lines = self.document.console();
        let new = lines.split_off(self.lines_read);
        self.lines_read += new.len();
        new
    }

    fn point(&mut self, action: PointerAction, clicks: Option<u32>) {
        self.document.pointer_input(PointerInput {
            clicks,
            ..PointerInput::mouse(action, self.place, self.modifiers)
        });
    }

    fn key(&mut self, key: &str, down: bool, shift: bool) {
        let doc = &mut self.document;
        let cancelled = doc.dispatch_host_key(key, down, false, false, false, false, shift);
        if down && !cancelled {
            if key == "Tab" {
                doc.move_focus(shift, false);
            } else if key.len() == 1 {
                doc.host_text_input("insert", key, "insertText");
            }
        }
        doc.finish_host_key();
    }

    fn step(&mut self, step: &str) {
        let (kind, rest) = step.split_once(' ').unwrap_or((step, ""));
        let words: Vec<&str> = rest.split(' ').collect();
        let button = match words[0] {
            "right" => PointerButton::Secondary,
            "middle" => PointerButton::Middle,
            _ => PointerButton::Primary,
        };
        match kind {
            "press" => {
                let key = rest.strip_prefix("Shift+").unwrap_or(rest);
                let shift = key != rest;
                if shift {
                    self.key("Shift", true, true);
                }
                self.key(key, true, shift);
                self.key(key, false, shift);
                if shift {
                    self.key("Shift", false, false);
                }
            },
            "move" => {
                self.place = (words[0].parse().unwrap(), words[1].parse().unwrap());
                self.point(PointerAction::Move, None);
            },
            "down" => {
                let count = words.get(1).map_or(1, |count| count.parse().unwrap());
                self.point(PointerAction::Press(button), Some(count));
            },
            "up" => self.point(PointerAction::Release(button), None),
            "hold" | "let" => {
                assert_eq!(rest, "Shift");
                self.modifiers.shift = kind == "hold";
            },
            "eval" => self.document.evaluate(rest).expect("a script that runs"),
            _ => panic!("unknown step {step}"),
        }
        self.turn();
    }
}

/// Plays the steps of `recorded` and answers what the page wrote, in the same form.
fn replay<E: ScriptEngine>(html: &str, recorded: &str) -> Vec<String> {
    let mut page = Page::<E>::open(html);
    let mut lines = page.lines();
    if recorded.starts_with("> ") {
        lines.clear();
    }
    for step in recorded.lines().filter_map(|line| line.strip_prefix("> ")) {
        lines.push(format!("> {step}"));
        page.step(step);
        lines.extend(page.lines());
    }
    lines
}

/// Where a button is released while another is held, Chrome gives the pointer no pressure and sends
/// no `auxclick`. The standard asks for both.
const AS_THE_STANDARD_SAYS: [(&str, &str); 2] = [
    (
        "pointermove d from - b0/2 d0 at 350,20 p1 mouse primary 1x1 0\n",
        "pointermove d from - b0/2 d0 at 350,20 p1 mouse primary 1x1 0.5\n",
    ),
    (
        "mouseup d from - b2/0 d0 at 350,20\n",
        "mouseup d from - b2/0 d1 at 350,20\n\
         auxclick d from - b2/0 d1 at 350,20 p1 mouse other 1x1 0\n",
    ),
];

fn as_in_chrome<E: ScriptEngine>(name: &str, html: &str, recorded: &str) {
    let mut wanted = recorded.to_owned();
    for (in_chrome, by_standard) in AS_THE_STANDARD_SAYS {
        wanted = wanted.replace(in_chrome, by_standard);
    }
    let expected: Vec<&str> = wanted.lines().collect();
    let lines = replay::<E>(html, recorded);
    if let Ok(folder) = std::env::var("POINTER_LOGS") {
        std::fs::write(format!("{folder}/{name}.txt"), lines.join("\n") + "\n").unwrap();
    }
    let mut step = "";
    for (index, line) in expected.iter().enumerate() {
        if line.starts_with("> ") {
            step = line;
        }
        let written = lines.get(index).map_or("", String::as_str);
        assert_eq!(written, *line, "{name}, line {index}, after \"{step}\"");
    }
    assert_eq!(lines.len(), expected.len(), "{name}: {:?}", lines.last());
}

fn copy_after_release<E: ScriptEngine>() {
    let mut page = Page::<E>::open(
        "<!doctype html><style>body { margin:0; font:20px monospace }
         iframe { position:absolute; top:80px; left:0; border:0 }</style>
         outside<iframe srcdoc='<!doctype html><body style=\"margin:0;font:20px monospace\">inside</body>'></iframe>",
    );
    for (y, word) in [(10.0, "outside"), (90.0, "inside")] {
        page.place = (1.0, y);
        page.point(PointerAction::Press(PointerButton::Primary), None);
        page.place = (150.0, y);
        page.point(PointerAction::Move, None);
        page.point(PointerAction::Release(PointerButton::Primary), None);
        assert_eq!(page.document.host_selected_text().as_deref(), Some(word));
        assert!(page.document.cancel_text_selection());
        assert_eq!(page.document.host_selected_text(), None);
        assert!(!page.document.cancel_text_selection());
    }
}

#[test]
fn copy_after_release_on_bole() {
    copy_after_release::<script_engine_boa::BoaEngine>();
}

#[cfg(all(genet_vano, target_pointer_width = "64"))]
#[test]
fn copy_after_release_on_vano() {
    copy_after_release::<script_engine_nova::NovaEngine>();
}

macro_rules! recorded {
    ($($name:ident),+) => {
        fn page(name: &str) -> (&'static str, &'static str) {
            match name {
                $(stringify!($name) => (
                    include_str!(concat!("fixtures/pointer/", stringify!($name), ".html")),
                    include_str!(concat!("fixtures/pointer/", stringify!($name), ".txt")),
                ),)+
                _ => panic!("no page {name}"),
            }
        }

        mod boa {
            $(#[test]
            fn $name() {
                let (html, recorded) = super::page(stringify!($name));
                super::as_in_chrome::<script_engine_boa::BoaEngine>(stringify!($name), html, recorded);
            })+
        }

        #[cfg(all(genet_vano, target_pointer_width = "64"))]
        mod vano {
            $(#[test]
            fn $name() {
                let (html, recorded) = super::page(stringify!($name));
                super::as_in_chrome::<script_engine_nova::NovaEngine>(stringify!($name), html, recorded);
            })+
        }
    };
}

recorded!(targets, clicks, capture, frames, frame_drag, foreign_frame, keys);
