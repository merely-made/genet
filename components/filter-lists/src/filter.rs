use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

use adblock::request::Request;
use netfetcher::{Asked, Destination, RequestFilter, Verdict};
use url::{Origin, Position, Url};

use crate::log::{Log, PageReport};
use crate::rules::{Hit, Judged, Purpose, Rules};

const LONGEST_WAIT: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct ListFilter {
    rules: Mutex<Current>,
    arrived: Condvar,
    choices: RwLock<Choices>,
    log: Mutex<Log>,
    changes: AtomicU64,
}

#[derive(Default)]
struct Current {
    rules: Arc<Rules>,
    awaited: bool,
}

#[derive(Default)]
struct Choices {
    unfiltered_sites: HashSet<String>,
    opened_hosts: HashSet<String>,
}

impl ListFilter {
    pub fn await_rules(&self) {
        self.current().awaited = true;
    }

    pub fn replace_rules(&self, rules: Rules) {
        *self.current() = Current {
            rules: Arc::new(rules),
            awaited: false,
        };
        self.arrived.notify_all();
    }

    pub fn leave_unfiltered(&self, sites: impl IntoIterator<Item = Origin>) {
        let sites = sites.into_iter().map(|site| site.ascii_serialization());
        self.choices_mut(|choices| choices.unfiltered_sites = sites.collect());
    }

    pub fn open_anyway(&self, page: &Url) {
        if let Some(host) = page.host_str() {
            self.choices_mut(|choices| choices.opened_hosts.insert(host.to_owned()));
        }
    }

    pub fn warning(&self, page: &Url) -> Option<Hit> {
        let asked = Asked {
            url: page,
            method: "GET",
            destination: Destination::Document,
            origin: None,
            visited_page: None,
        };
        let rules = self.current().rules.clone();
        match self.badware(&rules, &asked, &request(&asked)?) {
            Judged::Block(hit) => Some(hit),
            _ => None,
        }
    }

    pub fn report(&self, page: &Url) -> PageReport {
        self.log().report(address(page))
    }

    pub fn counts(&self, page: &Url) -> (u32, u32) {
        self.log().counts(address(page))
    }

    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::Relaxed)
    }

    fn badware(&self, rules: &Rules, asked: &Asked<'_>, request: &Request) -> Judged {
        let opened = |url: &Url| {
            let choices = self.choices.read().unwrap_or_else(PoisonError::into_inner);
            url.host_str()
                .is_some_and(|host| choices.opened_hosts.contains(host))
        };
        let page = asked.visited_page.unwrap_or(asked.url);
        if page.host_str() == asked.url.host_str() && opened(page) {
            return Judged::Pass;
        }
        rules.judge(Purpose::Badware, request)
    }

    fn content(&self, rules: &Rules, page: &Url, request: &Request) -> Judged {
        let site = page.origin().ascii_serialization();
        let choices = self.choices.read().unwrap_or_else(PoisonError::into_inner);
        if choices.unfiltered_sites.contains(&site) {
            return Judged::Pass;
        }
        drop(choices);
        rules.judge(Purpose::Content, request)
    }

    fn judge_page(&self, rules: &Rules, asked: &Asked<'_>, request: &Request) -> Judged {
        self.log().begin(address(asked.url));
        match self.badware(rules, asked, request) {
            Judged::Block(hit) => Judged::Block(hit),
            _ => match self.content(rules, asked.url, request) {
                Judged::Rewrite(url) => Judged::Rewrite(url),
                _ => Judged::Pass,
            },
        }
    }

    fn judge_part(&self, rules: &Rules, asked: &Asked<'_>, request: &Request) -> Judged {
        let page = asked
            .visited_page
            .filter(|page| address(page) != address(asked.url));
        let judged = match (self.badware(rules, asked, request), page) {
            (Judged::Pass, Some(page)) => self.content(rules, page, request),
            (judged, _) => judged,
        };
        if let Some(page) = page {
            let mut log = self.log();
            log.asked(address(page));
            if let Judged::Block(hit) = &judged {
                let url = asked.url.as_str();
                log.stopped(address(page), url, asked.destination, hit.clone());
                self.changes.fetch_add(1, Ordering::Relaxed);
            }
        }
        judged
    }

    fn rules(&self) -> Arc<Rules> {
        let (mut current, _) = self
            .arrived
            .wait_timeout_while(self.current(), LONGEST_WAIT, |current| current.awaited)
            .unwrap_or_else(PoisonError::into_inner);
        current.awaited = false;
        current.rules.clone()
    }

    fn current(&self) -> MutexGuard<'_, Current> {
        self.rules.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn choices_mut<T>(&self, change: impl FnOnce(&mut Choices) -> T) -> T {
        change(&mut self.choices.write().unwrap_or_else(PoisonError::into_inner))
    }

    fn log(&self) -> MutexGuard<'_, Log> {
        self.log.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl RequestFilter for ListFilter {
    fn judge(&self, asked: &Asked<'_>) -> Verdict {
        let Some(request) = request(asked) else {
            return Verdict::Pass;
        };
        let rules = self.rules();
        let judged = match asked.destination {
            Destination::Document => self.judge_page(&rules, asked, &request),
            _ => self.judge_part(&rules, asked, &request),
        };
        match judged {
            Judged::Pass => Verdict::Pass,
            Judged::Block(_) => Verdict::Block,
            Judged::Rewrite(url) => match Url::parse(&url) {
                Ok(url) if asked.method == "GET" && url != *asked.url => Verdict::Rewrite(url),
                _ => Verdict::Pass,
            },
        }
    }
}

fn request(asked: &Asked<'_>) -> Option<Request> {
    let url = asked.url.as_str();
    let origin = asked.origin.filter(|origin| origin.is_tuple());
    let asker = match (asked.destination, origin, asked.visited_page) {
        (Destination::Document, ..) => url.to_owned(),
        (_, Some(origin), _) => origin.ascii_serialization(),
        (_, None, Some(page)) => page.as_str().to_owned(),
        (_, None, None) => String::new(),
    };
    let kind = kind(asked.destination);
    Request::new(url, &asker, kind, asked.method)
        .or_else(|_| Request::new(url, "", kind, asked.method))
        .ok()
}

fn kind(destination: Destination) -> &'static str {
    match destination {
        Destination::Audio | Destination::Video => "media",
        Destination::Document => "document",
        Destination::Empty => "xmlhttprequest",
        Destination::Font => "font",
        Destination::Iframe => "subdocument",
        Destination::Image => "image",
        Destination::Script | Destination::Worker => "script",
        Destination::Style => "stylesheet",
        _ => "other",
    }
}

fn address(page: &Url) -> &str {
    &page[..Position::AfterQuery]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ListText;

    const NEWS: &str = "https://news.example/today";

    fn url(text: &str) -> Url {
        text.parse().unwrap()
    }

    fn filter(content: &str, badware: &str) -> ListFilter {
        let list = |name: &str, text: &str, purpose| ListText {
            name: name.to_owned(),
            text: text.to_owned(),
            purpose,
        };
        let filter = ListFilter::default();
        let (rules, _) = Rules::compile(&[
            list("Bad hosts", badware, Purpose::Badware),
            list("Ads", content, Purpose::Content),
        ]);
        filter.replace_rules(rules);
        filter
    }

    fn part(filter: &ListFilter, page: &str, asked: &str, destination: Destination) -> Verdict {
        let page = url(page);
        filter.judge(&Asked {
            url: &url(asked),
            method: "GET",
            destination,
            origin: Some(&page.origin()),
            visited_page: Some(&page),
        })
    }

    fn page(filter: &ListFilter, asked: &str) -> Verdict {
        filter.judge(&Asked {
            url: &url(asked),
            method: "GET",
            destination: Destination::Document,
            origin: None,
            visited_page: None,
        })
    }

    #[test]
    fn a_page_is_kept_from_what_the_lists_name() {
        let filter = filter(
            "||ads.example^$third-party\n@@||ads.example/needed.js$script\n/banner.$image\n",
            "",
        );
        let judge = |asked, destination| part(&filter, NEWS, asked, destination);
        use Destination::{Image, Script};
        assert_eq!(judge("https://ads.example/a.js", Script), Verdict::Block);
        assert_eq!(
            judge("https://ads.example/needed.js", Script),
            Verdict::Pass
        );
        assert_eq!(
            judge("https://news.example/banner.png", Image),
            Verdict::Block
        );
        assert_eq!(
            judge("https://news.example/banner.js", Script),
            Verdict::Pass
        );
        assert_eq!(
            part(
                &filter,
                "https://ads.example/",
                "https://ads.example/a.js",
                Script
            ),
            Verdict::Pass
        );
        assert_eq!(page(&filter, "https://ads.example/a.js"), Verdict::Pass);
    }

    #[test]
    fn the_report_names_the_list_and_the_rule_and_starts_over_with_the_page() {
        let filter = filter("||ads.example^\n", "");
        assert_eq!(page(&filter, NEWS), Verdict::Pass);
        let before = filter.changes();
        part(
            &filter,
            NEWS,
            "https://ads.example/a.png",
            Destination::Image,
        );
        part(
            &filter,
            NEWS,
            "https://news.example/b.png",
            Destination::Image,
        );
        assert!(filter.changes() > before);
        let report = filter.report(&url("https://news.example/today#part"));
        assert_eq!((report.asked, report.stopped), (2, 1));
        assert_eq!(filter.counts(&url(NEWS)), (2, 1));
        let blocked = &report.blocked[0];
        assert_eq!(blocked.url, "https://ads.example/a.png");
        assert_eq!(blocked.destination, Destination::Image);
        assert_eq!(blocked.hit.rule, "||ads.example^");
        assert_eq!(blocked.hit.list.as_deref(), Some("Ads"));
        assert_eq!(blocked.hit.purpose, Purpose::Content);
        page(&filter, NEWS);
        assert_eq!(filter.report(&url(NEWS)), PageReport::default());
    }

    #[test]
    fn a_site_can_be_left_unfiltered() {
        let filter = filter("||ads.example^\n", "||evil.example^\n");
        filter.leave_unfiltered([url("https://news.example/").origin()]);
        let judge = |from, asked| part(&filter, from, asked, Destination::Script);
        assert_eq!(judge(NEWS, "https://ads.example/a.js"), Verdict::Pass);
        assert_eq!(judge(NEWS, "https://evil.example/a.js"), Verdict::Block);
        let other = "http://news.example/";
        assert_eq!(judge(other, "https://ads.example/a.js"), Verdict::Block);
        filter.leave_unfiltered([]);
        assert_eq!(judge(NEWS, "https://ads.example/a.js"), Verdict::Block);
    }

    #[test]
    fn a_harmful_page_is_blocked_until_the_person_opens_it_anyway() {
        let filter = filter(
            "@@||evil.example^\n",
            "||evil.example^\n||worse.example^\n||old.example/get^$doc\n",
        );
        let evil = "https://evil.example/login";
        assert_eq!(page(&filter, evil), Verdict::Block);
        assert_eq!(page(&filter, "https://old.example/get?x"), Verdict::Block);
        assert_eq!(page(&filter, "https://old.example/"), Verdict::Pass);
        let hit = filter.warning(&url(evil)).unwrap();
        assert_eq!(hit.list.as_deref(), Some("Bad hosts"));
        assert_eq!(hit.purpose, Purpose::Badware);
        assert_eq!(filter.warning(&url(NEWS)), None);

        filter.open_anyway(&url(evil));
        assert_eq!(filter.warning(&url(evil)), None);
        assert_eq!(page(&filter, evil), Verdict::Pass);
        let judge = |from, asked| part(&filter, from, asked, Destination::Script);
        assert_eq!(judge(evil, "https://evil.example/a.js"), Verdict::Pass);
        assert_eq!(judge(evil, "https://worse.example/a.js"), Verdict::Block);
        assert_eq!(judge(NEWS, "https://evil.example/a.js"), Verdict::Block);
    }

    #[test]
    fn a_dangerous_list_of_plain_addresses_stops_those_pages() {
        let addresses = "https://old.example/get.html\n/trap[0-9]+$/\n||cdn.example/kit$script\n\
            ||shop.example/fake\n@@||shop.example/fake/warning\n";
        let filter = filter(addresses, addresses);
        let rule = |asked| filter.warning(&url(asked)).map(|hit| hit.rule);
        let stopped = "https://old.example/get.html";
        assert_eq!(page(&filter, stopped), Verdict::Block);
        assert_eq!(
            rule(stopped).as_deref(),
            Some("|https://old.example/get.html")
        );
        assert_eq!(
            rule("https://a.example/trap12").as_deref(),
            Some("/trap[0-9]+$/")
        );
        assert_eq!(
            rule("https://shop.example/fake").as_deref(),
            Some("||shop.example/fake")
        );
        assert_eq!(rule("https://shop.example/fake/warning"), None);
        assert_eq!(rule("https://cdn.example/kit"), None);
        assert_eq!(
            rule("https://find.example/?q=https://old.example/get.html"),
            None
        );
        let judge = |asked| part(&filter, NEWS, asked, Destination::Script);
        assert_eq!(judge("https://cdn.example/kit.js"), Verdict::Block);
        assert_eq!(judge("https://old.example/get.html"), Verdict::Block);
    }

    #[test]
    fn tracking_parameters_come_off_addresses() {
        let filter = filter("$removeparam=utm_source\n", "");
        let clean = Verdict::Rewrite(url("https://shop.example/a?b=1"));
        assert_eq!(
            page(&filter, "https://shop.example/a?utm_source=x&b=1"),
            clean
        );
        assert_eq!(page(&filter, "https://shop.example/a?b=1"), Verdict::Pass);
        let posted = Asked {
            url: &url("https://shop.example/a?utm_source=x"),
            method: "POST",
            destination: Destination::Document,
            origin: None,
            visited_page: None,
        };
        assert_eq!(filter.judge(&posted), Verdict::Pass);
    }

    #[test]
    fn a_request_without_a_page_is_checked_for_harm_only() {
        let filter = filter("||feeds.example^\n", "||evil.example^\n");
        let judge = |asked: &str| {
            filter.judge(&Asked {
                url: &url(asked),
                method: "GET",
                destination: Destination::Empty,
                origin: None,
                visited_page: None,
            })
        };
        assert_eq!(judge("https://feeds.example/a.xml"), Verdict::Pass);
        assert_eq!(judge("https://evil.example/a.xml"), Verdict::Block);
        assert_eq!(judge("data:text/plain,x"), Verdict::Pass);
    }

    #[test]
    fn an_address_that_is_its_own_page_is_checked_for_harm_only() {
        let filter = filter("||feeds.example^\n", "||evil.example^\n");
        let judge = |asked| part(&filter, asked, asked, Destination::Empty);
        assert_eq!(judge("https://feeds.example/a.xml"), Verdict::Pass);
        assert_eq!(judge("https://evil.example/a.xml"), Verdict::Block);
        let picture = "https://feeds.example/a.png";
        let judged = part(
            &filter,
            "https://feeds.example/a.xml",
            picture,
            Destination::Image,
        );
        assert_eq!(judged, Verdict::Block);
    }

    #[test]
    fn a_warning_does_not_wait_for_the_rules() {
        let filter = ListFilter::default();
        filter.await_rules();
        let started = std::time::Instant::now();
        assert_eq!(filter.warning(&url("https://evil.example/")), None);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn the_first_page_waits_for_the_rules() {
        let filter = Arc::new(ListFilter::default());
        filter.await_rules();
        let later = filter.clone();
        let compiling = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            let (rules, _) = Rules::compile(&[ListText {
                name: "Bad hosts".to_owned(),
                text: "||evil.example^".to_owned(),
                purpose: Purpose::Badware,
            }]);
            later.replace_rules(rules);
        });
        assert_eq!(page(&filter, "https://evil.example/"), Verdict::Block);
        compiling.join().unwrap();
    }

    #[test]
    fn a_page_without_an_address_of_its_own_counts_as_another_site() {
        let filter = filter("||ads.example^$third-party\n", "");
        let page = url("about:blank");
        let asked = Asked {
            url: &url("https://ads.example/a.js"),
            method: "GET",
            destination: Destination::Script,
            origin: Some(&page.origin()),
            visited_page: Some(&page),
        };
        assert_eq!(filter.judge(&asked), Verdict::Block);
    }
}
