use std::collections::HashMap;

use netfetcher::Destination;

use crate::Hit;

const MOST_PAGES: usize = 64;
const MOST_ADDRESSES: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    pub url: String,
    pub destination: Destination,
    pub hit: Hit,
    pub times: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageReport {
    pub asked: u32,
    pub stopped: u32,
    pub blocked: Vec<Blocked>,
}

#[derive(Default)]
pub(crate) struct Log {
    pages: HashMap<String, Page>,
    clock: u64,
}

#[derive(Default)]
struct Page {
    report: PageReport,
    used: u64,
}

impl Log {
    pub(crate) fn begin(&mut self, page: &str) {
        self.page(page).report = PageReport::default();
    }

    pub(crate) fn asked(&mut self, page: &str) {
        self.page(page).report.asked += 1;
    }

    pub(crate) fn stopped(&mut self, page: &str, url: &str, destination: Destination, hit: Hit) {
        let report = &mut self.page(page).report;
        report.stopped += 1;
        if let Some(known) = report.blocked.iter_mut().find(|known| known.url == url) {
            known.times += 1;
        } else if report.blocked.len() < MOST_ADDRESSES {
            report.blocked.push(Blocked {
                url: url.to_owned(),
                destination,
                hit,
                times: 1,
            });
        }
    }

    pub(crate) fn report(&self, page: &str) -> PageReport {
        self.pages
            .get(page)
            .map(|page| page.report.clone())
            .unwrap_or_default()
    }

    pub(crate) fn counts(&self, page: &str) -> (u32, u32) {
        self.pages
            .get(page)
            .map_or((0, 0), |page| (page.report.asked, page.report.stopped))
    }

    fn page(&mut self, address: &str) -> &mut Page {
        self.clock += 1;
        if !self.pages.contains_key(address) {
            self.make_room();
            self.pages.insert(address.to_owned(), Page::default());
        }
        let page = self.pages.get_mut(address).expect("inserted above");
        page.used = self.clock;
        page
    }

    fn make_room(&mut self) {
        if self.pages.len() < MOST_PAGES {
            return;
        }
        let oldest = self.pages.iter().min_by_key(|(_, page)| page.used);
        if let Some(address) = oldest.map(|(address, _)| address.clone()) {
            self.pages.remove(&address);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Purpose;

    fn hit() -> Hit {
        Hit {
            rule: "||ads.example^".to_owned(),
            list: None,
            purpose: Purpose::Content,
        }
    }

    #[test]
    fn an_address_is_listed_once_with_how_often_it_was_asked_for() {
        let mut log = Log::default();
        for url in [
            "https://ads.example/a",
            "https://ads.example/b",
            "https://ads.example/a",
        ] {
            log.asked("page");
            log.stopped("page", url, Destination::Image, hit());
        }
        log.asked("page");
        let report = log.report("page");
        assert_eq!((report.asked, report.stopped), (4, 3));
        let times: Vec<_> = report.blocked.iter().map(|blocked| blocked.times).collect();
        assert_eq!(times, [2, 1]);
        log.begin("page");
        assert_eq!(log.report("page"), PageReport::default());
    }

    #[test]
    fn the_log_stays_small() {
        let mut log = Log::default();
        for number in 0..MOST_ADDRESSES + 5 {
            log.stopped("page", &number.to_string(), Destination::Empty, hit());
        }
        let report = log.report("page");
        assert_eq!(report.blocked.len(), MOST_ADDRESSES);
        assert_eq!(report.stopped as usize, MOST_ADDRESSES + 5);
        for number in 0..MOST_PAGES {
            log.asked(&number.to_string());
        }
        assert_eq!(log.pages.len(), MOST_PAGES);
        assert_eq!(log.report("page"), PageReport::default());
        assert_eq!(log.report("0").asked, 1);
    }
}
