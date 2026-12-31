#![cfg(feature = "livery")]
//! Dialogs, popovers and fixed boxes in a page that is laid out: where they are and what a pointer
//! reaches.

use genet_scripted::LiveryScriptedDocument;
use script_engine_api::ScriptEngine;

const PAGE: &str = r#"<!doctype html><style>
    body { margin: 0; height: 2000px; }
    button { display: block; box-sizing: border-box; width: 60px; height: 20px; margin: 0;
        padding: 0; border: 0; }
    dialog, [popover] { box-sizing: border-box; width: 80px; height: 60px; max-width: none;
        max-height: none; margin: 0; padding: 0; border: 0; left: 100px; top: 100px; right: auto;
        bottom: auto; }
    #narrow { position: relative; width: 30px; height: 30px; overflow: hidden; }
    #bar { position: fixed; left: 0; top: 60px; width: 40px; height: 10px; }
</style><button id=page>page</button>
<button id=opener popovertarget=tip>tip</button>
<div id=narrow><dialog id=dialog><button id=inside>inside</button></dialog>
<div id=tip popover><button id=item>item</button></div></div>
<div id=bar></div>"#;

struct Page<E: ScriptEngine>(LiveryScriptedDocument<E>);

impl<E: ScriptEngine> Page<E> {
    fn new() -> Self {
        let mut page = Self(LiveryScriptedDocument::<E>::parse(PAGE).unwrap());
        page.0.frame(300, 200);
        page.run(
            "var log = [];
             for (const e of document.querySelectorAll('[id]')) globalThis[e.id + '_'] = e;
             for (const e of document.querySelectorAll('button'))
                 e.addEventListener('click', () => log.push(e.id));
             dialog_.addEventListener('close', () => log.push('closed'));
             var at = (x, y) => { const e = document.elementFromPoint(x, y); return e && (e.id || e.localName); };
             var place = e => { const r = e.getBoundingClientRect(); return [r.x, r.y, r.width, r.height].join(); };",
        );
        page
    }

    fn run(&mut self, source: &str) {
        self.0.evaluate(source).unwrap();
        self.0.pump(0.0);
        self.0.frame(300, 200);
    }

    fn read(&mut self, source: &str) -> String {
        self.0.evaluate_to_string(source).unwrap()
    }

    fn click(&mut self, x: f32, y: f32) -> String {
        self.0.click_at(x, y);
        self.0.pump(0.0);
        self.0.frame(300, 200);
        self.read("log.splice(0).join()")
    }
}

fn a_dialog_keeps_the_page_from_being_clicked<E: ScriptEngine>() {
    let mut page = Page::<E>::new();
    assert_eq!(page.click(10.0, 10.0), "page");

    page.run("dialog_.showModal()");
    assert_eq!(page.read("place(dialog_)"), "100,100,80,60");
    assert_eq!(page.read("at(110, 110)"), "inside");
    assert_eq!(page.read("at(170, 150)"), "dialog");
    assert_eq!(page.read("at(10, 10)"), "dialog", "its backdrop");
    assert_eq!(page.click(10.0, 10.0), "");
    assert_eq!(page.click(110.0, 110.0), "inside");

    page.run("dialog_.close()");
    assert_eq!(page.read("at(10, 10)"), "page");
    assert_eq!(page.click(10.0, 10.0), "closed,page");
}

fn a_click_beside_a_dialog_can_close_it<E: ScriptEngine>() {
    let mut page = Page::<E>::new();
    page.run("dialog_.closedBy = 'any'; dialog_.showModal()");
    assert_eq!(page.click(170.0, 150.0), "");
    assert_eq!(page.read("dialog_.open"), "true");
    assert_eq!(page.click(250.0, 150.0), "closed");
    assert_eq!(page.read("dialog_.open"), "false");
}

fn a_click_beside_a_popover_closes_it<E: ScriptEngine>() {
    let mut page = Page::<E>::new();
    assert_eq!(page.click(10.0, 30.0), "opener");
    assert_eq!(page.read("tip_.matches(':popover-open')"), "true");
    assert_eq!(page.read("place(tip_)"), "100,100,80,60");
    assert_eq!(page.click(110.0, 110.0), "item");
    assert_eq!(page.read("tip_.matches(':popover-open')"), "true");
    assert_eq!(page.click(10.0, 10.0), "page", "the page stays usable");
    assert_eq!(page.read("tip_.matches(':popover-open')"), "false");
    assert_eq!(page.click(10.0, 30.0), "opener");
    assert_eq!(page.click(10.0, 30.0), "opener");
    assert_eq!(page.read("tip_.matches(':popover-open')"), "false");
}

fn a_fixed_box_keeps_its_place_for_scripts<E: ScriptEngine>() {
    let mut page = Page::<E>::new();
    assert_eq!(page.read("place(bar_)"), "0,60,40,10");
    page.run("scrollTo(0, 500)");
    assert_eq!(page.read("scrollY"), "500");
    assert_eq!(page.read("place(bar_)"), "0,60,40,10");
    assert_eq!(page.read("place(page_)"), "0,-500,60,20");
    assert_eq!(page.read("at(10, 65)"), "bar");
    page.run("dialog_.showModal()");
    assert_eq!(page.read("place(dialog_)"), "100,100,80,60");
    assert_eq!(page.read("at(110, 110)"), "inside");
    page.run("scrollTo(0, 700)");
    assert_eq!(page.click(110.0, 110.0), "inside");
    assert_eq!(
        page.read("[bar_.offsetTop, bar_.offsetParent].join()"),
        "60,"
    );
}

fn scrolling_to_an_element_happens_at_once<E: ScriptEngine>() {
    let mut page = Page::<E>::new();
    page.run(
        "document.body.insertAdjacentHTML('beforeend',
             '<div style=\"height: 900px\"></div><details id=more><summary>more</summary>' +
             '<div id=box style=\"height: 100px; overflow: auto\"><div style=\"height: 300px\"></div>' +
             '<p id=deep style=\"margin: 0; font: 10px/20px serif\">deep</p></div></details>');
         var deep = document.getElementById('deep'), box = document.getElementById('box');
         var top_ = () => Math.round(deep.getBoundingClientRect().top);",
    );
    assert_eq!(page.read("page_.scrollIntoView(); scrollY"), "0");
    assert_eq!(
        page.read("location.hash = '#deep'; document.getElementById('more').open"),
        "true"
    );
    assert_eq!(
        page.read("[top_(), scrollY > 800, box.scrollTop].join()"),
        "0,true,220"
    );
    page.0.frame(300, 200);
    assert_eq!(page.read("[top_(), box.scrollTop].join()"), "0,220");
    assert_eq!(
        page.read("deep.scrollIntoView({ block: 'end' }); top_()"),
        "180"
    );
    assert_eq!(
        page.read("deep.scrollIntoView({ block: 'center' }); top_()"),
        "90"
    );
    page.run("scrollTo(0, 0); deep.scrollIntoView({ block: 'nearest' })");
    assert_eq!(page.read("top_()"), "180");
}

fn unstyled_modal_dialog_centers_short_and_wrapped_content<E: ScriptEngine>() {
    let mut page = LiveryScriptedDocument::<E>::parse(
        "<!doctype html><dialog id=modal><span id=copy></span><button>Close</button></dialog>",
    )
    .unwrap();
    page.frame(1000, 700);
    for (copy, expected) in [
        ("Short".to_owned(), "true,true,false"),
        (
            "A long unstyled dialog with enough words to wrap across the viewport. ".repeat(16),
            "true,true,true",
        ),
    ] {
        page.evaluate(&format!(
            "document.getElementById('copy').textContent = {copy:?};
             var modal = document.getElementById('modal'); modal.showModal()"
        ))
        .unwrap();
        page.pump(0.0);
        page.frame(1000, 700);
        assert_eq!(
            page.evaluate_to_string(
                "var r = modal.getBoundingClientRect();
             [Math.abs(r.left + r.width/2 - 500) <= 1,
              Math.abs(r.top + r.height/2 - 350) <= 1,
              r.width > 500].join()"
            )
            .unwrap(),
            expected
        );
        page.evaluate("modal.close()").unwrap();
    }
}

macro_rules! both_engines {
    ($($name:ident),* $(,)?) => {
        $(mod $name {
            #[test]
            fn boa() {
                super::$name::<script_engine_boa::BoaEngine>();
            }
            #[cfg(all(genet_vano, target_pointer_width = "64"))]
            #[test]
            fn nova() {
                super::$name::<script_engine_nova::NovaEngine>();
            }
        })*
    };
}

both_engines!(
    unstyled_modal_dialog_centers_short_and_wrapped_content,
    a_dialog_keeps_the_page_from_being_clicked,
    a_click_beside_a_dialog_can_close_it,
    a_click_beside_a_popover_closes_it,
    a_fixed_box_keeps_its_place_for_scripts,
    scrolling_to_an_element_happens_at_once,
);
