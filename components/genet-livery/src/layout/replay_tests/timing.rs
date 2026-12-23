use std::time::{Duration, Instant};

use super::super::scroll_batch::take_phases;
use super::*;

const RUNS: usize = 3;

fn median(mut runs: Vec<Duration>) -> f64 {
    runs.sort();
    runs[runs.len() / 2].as_secs_f64() * 1_000.0
}

/// `cargo test --release -p genet-livery replay_timing -- --ignored --nocapture`
#[test]
#[ignore = "a release timing"]
fn replay_timing() {
    for (rows, class) in [(1_000, ""), (5_000, ""), (5_000, " class=loose")] {
        let html = list_html(rows).replace("id=rows", &format!("id=rows{class}"));
        let mut page = Page::new(&html);
        let device = Device::screen(WIDTH, HEIGHT);
        let states = InteractionStates::default();
        let cascade = resolve_styles(&page.dom, &page.sheets, &device, &states);
        let full = (0..RUNS)
            .map(|_| {
                let started = Instant::now();
                let _ = layout_with_text_system(
                    &page.dom,
                    &cascade,
                    WIDTH,
                    HEIGHT,
                    ViewportSizes::uniform(WIDTH, HEIGHT),
                    &mut page.text,
                    &HashMap::<String, Vec<u8>>::new(),
                );
                started.elapsed()
            })
            .collect();
        println!("{rows} rows{class}: full layout {:.2} ms", median(full));
        let row = format!("r{}", rows / 2);
        let edits: [(&str, &dyn Fn(&mut ScriptedDom, usize)); 4] = [
            ("text", &|dom, run| {
                set_text(dom, &row, ["abcde", "fghij"][run % 2])
            }),
            ("grow", &|dom, run| {
                set_text(dom, &row, &"several words ".repeat(1 + 9 * (run % 2)))
            }),
            ("class", &|dom, run| {
                let node = by_id(dom, &row);
                dom.set_attribute(node, attr("class"), ["row tall", "row"][run % 2]);
            }),
            ("insert", &|dom, run| {
                add_row(dom, &format!("n{run}"), Some(&row))
            }),
        ];
        for (name, edit) in edits {
            let mut layouts = Vec::new();
            for run in 0..RUNS {
                edit(&mut page.dom, run);
                take_phases();
                let started = Instant::now();
                let retained = page.relayout();
                layouts.push(started.elapsed());
                assert!(retained, "{name} at {rows}: {:?}", page.work.route);
            }
            println!(
                "{rows} rows{class}: {name} restyle and layout {:.2} ms, {} boxes, {:?}",
                median(layouts),
                page.work.formatted_fragments,
                page.work.route
            );
            for (phase, elapsed) in take_phases() {
                println!("rows    {phase} {:.2} ms", elapsed.as_secs_f64() * 1_000.0);
            }
        }
    }
}
