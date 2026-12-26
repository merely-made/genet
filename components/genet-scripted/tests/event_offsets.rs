use genet_livery::Device;
use genet_scripted::LiveryCssom;
use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

const CSS: &str = "body { margin: 8px; height: 3000px; } \
    #plain { width: 100px; height: 40px; border: 5px solid; padding: 3px; } \
    #placed { position: relative; left: 20px; width: 200px; height: 60px; border: 4px solid; } \
    #inplaced { margin: 10px; width: 50px; height: 20px; border: 2px solid; } \
    #scaled { transform: scale(2); transform-origin: 0 0; width: 60px; height: 20px; \
              border: 1px solid; margin-bottom: 40px; } \
    #inscaled { width: 30px; height: 10px; margin: 3px; } \
    #turned { transform: rotate(90deg); width: 60px; height: 60px; border: 3px solid; } \
    #scroller { overflow: hidden; width: 100px; height: 60px; border: 2px solid; } \
    #tall { width: 300px; height: 300px; } \
    #faded { opacity: 0.5; width: 80px; height: 30px; } \
    #infaded { width: 20px; height: 20px; margin: 5px; } \
    #outer { display: block; border: 3px solid; } \
    #lost { display: none; } \
    #four { position: absolute; left: 100px; top: 100px; width: 60px; height: 20px; \
            border: 1px solid; transform: scale(4); transform-origin: 0 0; } \
    #half { position: absolute; left: 20.5px; top: 30.25px; width: 50px; height: 20px; \
            border: 1px solid; }";

const HTML: &str = "<!DOCTYPE html><body><div id=plain></div>\
    <div id=placed><div id=inplaced></div></div>\
    <div id=scaled><div id=inscaled></div></div>\
    <div id=turned></div>\
    <div id=scroller><div id=tall></div></div>\
    <div id=faded><div id=infaded></div></div>\
    <svg id=outer width=100 height=60><g transform='translate(10 5)'>\
    <rect id=rect width=30 height=30 x=20 y=10 /></g>\
    <svg id=nested x=60 y=10 width=30 height=30 viewBox='0 0 10 10'>\
    <circle id=circle cx=5 cy=5 r=5 /></svg></svg>\
    <div id=lost></div><div id=four></div><div id=half></div></body>";

const ASK: &str = "document.getElementById('scroller').scrollTop = 50; scrollTo(0, 30);
    function ask(id, x, y, Kind, type) {
      var target = document.getElementById(id), answer;
      type = type || 'mousemove';
      function note(event) {
        answer = [event.pageX, event.pageY, event.offsetX, event.offsetY, event.layerX, event.layerY];
      }
      target.addEventListener(type, note, { once: true });
      target.dispatchEvent(new (Kind || MouseEvent)(type,
        { bubbles: true, view: window, clientX: x, clientY: y }));
      return answer.join(' ');
    }";

/// Element, `clientX`, `clientY`, then the places that Chrome 159 gives.
const PLACES: [(&str, i32, i32, &str); 14] = [
    ("plain", 20, 9, "20 39 7 26 20 39"),
    ("inplaced", 50, 60, "50 90 6 10 22 26"),
    ("placed", 128, 70, "128 100 96 32 100 36"),
    ("inscaled", 25, 115, "25 145 5 3 17 13"),
    ("scaled", 108, 111, "108 141 49 4 100 9"),
    ("turned", 20, 173, "20 203 6 51 -54 9"),
    ("tall", 22, 240, "22 270 12 58 22 270"),
    ("infaded", 20, 300, "20 330 7 1 12 1"),
    ("faded", 68, 300, "68 330 60 1 60 1"),
    ("rect", 50, 330, "50 360 39 -2 50 360"),
    ("circle", 80, 345, "80 375 69 13 80 375"),
    ("nested", 72, 340, "72 370 61 8 72 370"),
    ("outer", 13, 325, "13 355 2 -7 13 355"),
    ("lost", 40, 50, "40 80 40 80 40 80"),
];

/// Element, `clientX`, `clientY`, then what Chrome 159 gives for a mouse and a pointer event.
const FRACTIONS: [(&str, i32, i32, &str, &str); 6] = [
    ("four", 105, 106, "105 106 0 1 5 6", "105 106 0.25 0.5 5 6"),
    (
        "four",
        107,
        101,
        "107 101 1 -1 7 1",
        "107 101 0.75 -0.75 7 1",
    ),
    ("four", 100, 99, "100 99 -1 -1 0 -1", "100 99 -1 -1.25 0 -1"),
    ("half", 22, 32, "22 32 1 1 1 1", "22 32 0.5 0.75 1 1"),
    ("half", 21, 31, "21 31 -1 0 0 0", "21 31 -0.5 -0.25 0 0"),
    (
        "half",
        20,
        30,
        "20 30 -2 -1 -1 -1",
        "20 30 -1.5 -1.25 -1 -1",
    ),
];

fn page<E: ScriptEngine>() -> (Runtime<E>, LiveryCssom) {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime.load_dom(&StaticDocument::parse(HTML));
    let cssom = LiveryCssom::install(&mut runtime, &[CSS], Device::screen(800.0, 600.0));
    cssom.frame(&mut runtime, 800, 600).expect("first frame");
    runtime.set_viewport_size(800.0, 600.0);
    runtime.eval(ASK).expect("script");
    (runtime, cssom)
}

fn read<E: ScriptEngine>(runtime: &mut Runtime<E>, source: &str) -> String {
    let value = runtime.eval(source).expect("script");
    runtime.value_to_string(&value).expect("text")
}

fn mouse_events_know_their_place_in_the_target<E: ScriptEngine>() {
    let (mut runtime, _cssom) = page::<E>();
    let wrong: Vec<String> = PLACES
        .iter()
        .filter_map(|&(id, x, y, expected)| {
            let answer = read(&mut runtime, &format!("ask('{id}', {x}, {y})"));
            (answer != expected).then(|| format!("{id}: expected {expected}, got {answer}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn only_pointer_events_keep_fractions<E: ScriptEngine>() {
    let (mut runtime, _cssom) = page::<E>();
    runtime.eval("scrollTo(0, 0)").expect("scroll");
    for (id, x, y, mouse, pointer) in FRACTIONS {
        let answers = read(
            &mut runtime,
            &format!(
                "[ask('{id}', {x}, {y}), ask('{id}', {x}, {y}, PointerEvent, 'pointermove'),
                  ask('{id}', {x}, {y}, PointerEvent, 'click')].join()"
            ),
        );
        assert_eq!(
            answers,
            format!("{mouse},{pointer},{mouse}"),
            "{id} {x} {y}"
        );
    }
}

fn inline_targets_measure_from_their_first_box<E: ScriptEngine>() {
    let (mut runtime, _cssom) = page::<E>();
    let answer = read(
        &mut runtime,
        "var text = document.createElement('p');
         text.innerHTML = '<span id=word style=\"border: 6px solid; padding: 4px\">word</span> more';
         document.body.insertBefore(text, document.body.firstChild);
         scrollTo(0, 0);
         var box = document.getElementById('word').getClientRects()[0];
         ask('word', box.left + 2, Math.ceil(box.top) + 9).split(' ').slice(2, 4).join()",
    );
    assert_eq!(answer, "-4,3");
}

macro_rules! both {
    ($($case:ident),* $(,)?) => {
        mod boa {
            $(#[test]
            fn $case() {
                super::$case::<script_engine_boa::BoaEngine>();
            })*
        }
        #[cfg(all(genet_vano, target_pointer_width = "64"))]
        mod nova {
            $(#[test]
            fn $case() {
                super::$case::<script_engine_nova::NovaEngine>();
            })*
        }
    };
}

both!(
    mouse_events_know_their_place_in_the_target,
    only_pointer_events_keep_fractions,
    inline_targets_measure_from_their_first_box,
);
