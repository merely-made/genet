#![cfg(feature = "livery")]
//! `innerText` in a page with styles, which follows every change at once.

use genet_scripted::LiveryScriptedDocument;
use script_engine_api::ScriptEngine;

const PAGE: &str =
    "<!doctype html><style>.off { display: none } .loud { text-transform: uppercase }
    </style><div id=page> one <b id=b>two</b><p id=p>three</p><script>1</script></div>";

fn inner_text_follows_the_styles<E: ScriptEngine>() {
    let mut page = LiveryScriptedDocument::<E>::parse(PAGE).unwrap();
    page.frame(300, 200);
    page.evaluate("var by = id => document.getElementById(id);")
        .unwrap();
    let mut read = |source: &str| page.evaluate_to_string(source).unwrap();
    assert_eq!(read("by('page').innerText"), "one two\n\nthree");
    assert_eq!(read("by('b').outerText"), "two");
    assert_eq!(
        read("by('b').className = 'loud'; by('page').innerText"),
        "one TWO\n\nthree"
    );
    assert_eq!(
        read("by('p').className = 'off'; by('page').innerText"),
        "one TWO"
    );
    assert_eq!(read("by('p').innerText"), "three");
    assert_eq!(
        read("by('b').innerText = 'x\\n y'; by('page').innerText"),
        "one X\nY"
    );
}

macro_rules! both_engines {
    ($($name:ident),* $(,)?) => {
        mod boa {
            $(#[test] fn $name() { super::$name::<script_engine_boa::BoaEngine>(); })*
        }
        #[cfg(all(genet_vano, target_pointer_width = "64"))]
        mod nova {
            $(#[test] fn $name() { super::$name::<script_engine_nova::NovaEngine>(); })*
        }
    };
}

both_engines!(inner_text_follows_the_styles);
