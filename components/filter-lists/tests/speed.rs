use std::fmt::Write;
use std::time::Instant;

use filter_lists::{ListFilter, ListText, Purpose, Rules};
use netfetcher::{Asked, Destination, RequestFilter, Verdict};
use url::Url;

const REQUESTS: usize = 20_000;

fn list(rules: usize) -> String {
    let mut text = String::from("! Title: Made up\n");
    for rule in 0..rules {
        let _ = match rule % 20 {
            0..=12 => writeln!(text, "||host{rule}.example^$third-party"),
            13 | 14 => writeln!(text, "/banner{rule}/*.gif$image"),
            15 | 16 => writeln!(
                text,
                "||cdn{rule}.example/ad/$script,domain=a.example|b{rule}.example"
            ),
            17 => writeln!(
                text,
                "@@||host{rule}.example/needed/$script,domain=c{rule}.example"
            ),
            18 => writeln!(text, "-ad-{rule}x"),
            _ => writeln!(
                text,
                "/^https?:\\/\\/track{rule}\\.example\\/[a-z]{{8}}\\.js$/$script"
            ),
        };
    }
    text
}

fn resident_mb() -> f64 {
    let pages = std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|text| text.split(' ').nth(1)?.parse::<f64>().ok());
    pages.unwrap_or_default() * 4096.0 / 1e6
}

#[test]
#[ignore = "prints how long lists of several sizes take"]
fn list_size_table() {
    println!("| Rules | Compile, ms | Memory, MB | One request, µs | Blocked |");
    println!("| ---: | ---: | ---: | ---: | ---: |");
    for rules in [5_000, 50_000, 200_000] {
        let text = list(rules);
        let before = resident_mb();
        let start = Instant::now();
        let (compiled, _) = Rules::compile(&[ListText {
            name: "Made up".to_owned(),
            text,
            purpose: Purpose::Content,
        }]);
        let compile = start.elapsed().as_secs_f64() * 1e3;
        let filter = ListFilter::default();
        filter.replace_rules(compiled);
        let memory = resident_mb() - before;

        let page = Url::parse("https://news.example/today").unwrap();
        let origin = page.origin();
        let urls: Vec<Url> = (0..REQUESTS)
            .map(|request| {
                let host = if request % 5 == 0 { "host" } else { "static" };
                format!(
                    "https://{host}{request}.example/assets/2026/12/a-{request}/main.js?v=12&x=y"
                )
                .parse()
                .unwrap()
            })
            .collect();
        let start = Instant::now();
        let blocked = urls
            .iter()
            .filter(|url| {
                let asked = Asked {
                    url,
                    method: "GET",
                    destination: Destination::Script,
                    origin: Some(&origin),
                    visited_page: Some(&page),
                };
                filter.judge(&asked) == Verdict::Block
            })
            .count();
        let each = start.elapsed().as_secs_f64() * 1e6 / REQUESTS as f64;
        println!("| {rules} | {compile:.0} | {memory:.0} | {each:.1} | {blocked} |");
    }
}
