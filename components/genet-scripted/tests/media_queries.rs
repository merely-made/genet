#![cfg(feature = "livery")]

use genet_document_resources::{ResourceResponse, ResourceResponseSnapshot};
use genet_scripted::{LiveryScriptedDocument, ScriptedDocumentOptions};
use script_engine_api::ScriptEngine;
use script_runtime_api::{SharedWindowMetrics, WindowMetrics};

const METRICS: WindowMetrics = WindowMetrics {
    outer_width: 420,
    outer_height: 380,
    screen_width: 1920,
    screen_height: 1080,
    device_pixel_ratio: 2.0,
};

fn document<E: ScriptEngine>(source: &str) -> LiveryScriptedDocument<E> {
    let mut resources = ResourceResponseSnapshot::default();
    for (path, body) in [
        (
            "outer.css",
            "@import url(inner.css) (max-width: 500px); p { z-index: 1 }",
        ),
        ("inner.css", "p { order: 2 }"),
    ] {
        let url = format!("https://example.test/{path}");
        let response = ResourceResponse::new(url.clone(), body.as_bytes().to_vec());
        resources.insert(url, response.with_content_type("text/css"));
    }
    let metrics = SharedWindowMetrics::default();
    *metrics.write().unwrap() = Some(METRICS);
    LiveryScriptedDocument::<E>::from_body_with_options(
        source,
        resources,
        "https://example.test/page",
        ScriptedDocumentOptions {
            window_metrics: Some(metrics),
            ..ScriptedDocumentOptions::default()
        },
    )
    .expect("load the document")
}

fn console<E: ScriptEngine>(source: &str) -> Vec<String> {
    let mut document = document::<E>(source);
    for turn in 0..4 {
        document.pump(f64::from(turn) * 16.0);
    }
    document.console()
}

fn a_media_list_is_a_live_view_of_its_rule<E: ScriptEngine>() {
    let source = r#"<!DOCTYPE html><style>@media screen and (min-width: 480px), print { p { z-index: 3 } }</style><p></p><script>
        const rule = document.styleSheets[0].cssRules[0], media = rule.media;
        const layer = () => getComputedStyle(document.querySelector('p')).zIndex;
        const show = () => console.log([media.length, media.mediaText, media[0], media[1], media.item(2), layer()].join('|'));
        show();
        media.deleteMedium('print');
        media.appendMedium('SPEECH');
        media.appendMedium('speech');
        media.appendMedium('all, print');
        show();
        for (const attempt of [() => media.deleteMedium('print'), () => media.deleteMedium(), () => new MediaList()]) {
            try { attempt(); } catch (error) { console.log(error.name); }
        }
        rule.media = 'print';
        show();
        media.mediaText = null;
        show();
        media.mediaText = '(min-width';
        media.appendMedium('not (color)');
        show();
        console.log([rule.media === media, media instanceof MediaList, String(media), rule.cssText.split(' {')[0]].join('|'));
        </script>"#;
    assert_eq!(
        console::<E>(source),
        [
            "2|screen and (min-width: 480px), print|screen and (min-width: 480px)|print||3",
            "2|screen and (min-width: 480px), speech|screen and (min-width: 480px)|speech||3",
            "NotFoundError",
            "TypeError",
            "TypeError",
            "1|print|print|||auto",
            "0|||||3",
            "2|(min-width), not (color)|(min-width)|not (color)||auto",
            "true|true|(min-width), not (color)|@media (min-width), not (color)",
        ]
    );
}

fn a_sheet_and_its_imports_have_media_of_their_own<E: ScriptEngine>() {
    let source = r#"<!DOCTYPE html><style media="all">@import url(outer.css) screen;</style><p></p><script>
        const sheet = document.styleSheets[0], outer = sheet.cssRules[0], inner = outer.styleSheet.cssRules[0];
        const p = getComputedStyle(document.querySelector('p'));
        const show = () => console.log([sheet.media.mediaText, outer.media.mediaText, inner.media.mediaText, p.zIndex, p.order].join('|'));
        show();
        console.log([outer.styleSheet.cssRules.length, outer.styleSheet.cssRules[1].cssText, outer.cssText, inner.cssText].join('|'));
        inner.media = '(max-width: 5000px)';
        show();
        outer.styleSheet.media.mediaText = 'print';
        show();
        outer.media.appendMedium('screen');
        show();
        sheet.media = 'print';
        show();
        </script>"#;
    assert_eq!(
        console::<E>(source),
        [
            "all|screen|(max-width: 500px)|1|0",
            "2|p { z-index: 1; }|@import url(\"outer.css\") screen;|@import url(\"inner.css\") (max-width: 500px);",
            "all|screen|(max-width: 5000px)|1|2",
            "all|print|(max-width: 5000px)|auto|0",
            "all|print, screen|(max-width: 5000px)|1|2",
            "print|print, screen|(max-width: 5000px)|auto|0",
        ]
    );
}

fn a_container_rule_lists_its_conditions<E: ScriptEngine>() {
    let source = r#"<!DOCTYPE html><style>
        @container Card ( WIDTH>100px ) { } @container (width) { } @container a (width), b { }
        </style><script>
        for (const rule of document.styleSheets[0].cssRules) {
            const conditions = rule.conditions.map(condition => condition.name + '/' + condition.query);
            console.log([rule.conditionText, rule.containerName, rule.containerQuery, conditions.join(' '), Object.isFrozen(rule.conditions)].join('|'));
        }
        </script>"#;
    assert_eq!(
        console::<E>(source),
        [
            "Card (width > 100px)|Card|(width > 100px)|Card/(width > 100px)|true",
            "(width)||(width)|/(width)|true",
            "a (width), b|||a/(width) b/|true",
        ]
    );
}

fn a_media_query_list_is_an_event_target<E: ScriptEngine>() {
    let source = r#"<!DOCTYPE html><script>
        const narrow = matchMedia('(max-width: 500px)'), wide = matchMedia('(width > 500px)');
        console.log([narrow instanceof MediaQueryList, narrow instanceof EventTarget, String(narrow),
            matchMedia('::').media, matchMedia('').matches].join('|'));
        const seen = name => event => console.log([name, event.type, event.media, event.matches, event.isTrusted,
            event instanceof MediaQueryListEvent, event.target === narrow].join('|'));
        wide.onchange = seen('wide');
        narrow.addListener({ handleEvent: seen('narrow') });
        narrow.addEventListener('change', () => console.log('once'), { once: true });
        const never = () => console.log('never');
        narrow.addListener(never);
        narrow.removeListener(never);
        console.log(new MediaQueryListEvent('x', { media: 'print', matches: 1 }).media);
        </script>"#;
    let mut document = document::<E>(source);
    let mut frames = [300, 800, 400].into_iter();
    let mut show = |turn: u32| {
        let _ = document.frame(frames.next().unwrap(), 300);
        document.pump(f64::from(turn) * 16.0);
    };
    for turn in 1..=3 {
        show(turn);
    }
    let console = document.console();
    assert_eq!(
        console[..2],
        ["true|true|[object MediaQueryList]|not all|true", "print"]
    );
    assert_eq!(
        console[2..],
        [
            "narrow|change|(max-width: 500px)|true|true|true|true",
            "once",
            "wide|change|(width > 500px)|false|true|true|false",
            "narrow|change|(max-width: 500px)|false|true|true|true",
            "wide|change|(width > 500px)|true|true|true|false",
            "narrow|change|(max-width: 500px)|true|true|true|true",
            "wide|change|(width > 500px)|false|true|true|false",
        ]
    );
}

fn the_screen_and_its_resolution_come_from_the_host<E: ScriptEngine>() {
    let source = r#"<!DOCTYPE html><script>
        const queries = ['(device-width: 1920px)', '(device-height: 1080px)', '(min-resolution: 2dppx)', '(resolution: 96dpi)'];
        setTimeout(() => {
            console.log([screen.width, screen.height, screen.availWidth, screen.colorDepth, String(screen), outerWidth].join('|'));
            console.log(queries.map(query => matchMedia(query).matches).join('|'));
        }, 0);
        </script>"#;
    let mut document = document::<E>(source);
    let _ = document.frame(400, 300);
    document.pump(16.0);
    assert_eq!(
        document.console(),
        [
            "1920|1080|1920|24|[object Screen]|420",
            "true|true|true|false",
        ]
    );
}

macro_rules! on_both_engines {
    ($($name:ident),+ $(,)?) => {
        mod bole {
            $(#[test]
            fn $name() {
                super::$name::<script_engine_boa::BoaEngine>();
            })+
        }

        #[cfg(all(genet_vano, target_pointer_width = "64"))]
        mod vano {
            $(#[test]
            fn $name() {
                super::$name::<script_engine_nova::NovaEngine>();
            })+
        }
    };
}

on_both_engines!(
    a_media_list_is_a_live_view_of_its_rule,
    a_sheet_and_its_imports_have_media_of_their_own,
    a_container_rule_lists_its_conditions,
    a_media_query_list_is_an_event_target,
    the_screen_and_its_resolution_come_from_the_host,
);
