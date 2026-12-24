//! Which tests a run read, and what it drew with, as its result files name them.

use std::path::Path;

use paredros::{Suite, Suites};
use serde::{Deserialize, Serialize};

const WEB_TESTS: &str = "wpt/tests";

/// The files of a suite: upstream's commit, and the Git tree of the copy that ran.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct SuiteRan {
    pub path: String,
    pub commit: String,
    pub tree: String,
}

impl SuiteRan {
    /// Fails if a file of the suite is not as Git has it, since then no commit names it.
    pub(crate) fn of(suite: &Suite) -> paredros::Result<SuiteRan> {
        suite.check("")?;
        Ok(SuiteRan {
            path: suite.listed().path.clone(),
            commit: suite.commit().to_string(),
            tree: suite.tree()?,
        })
    }
}

/// The web platform tests in paredros.
pub(crate) fn web_tests() -> paredros::Result<Suite> {
    Suites::beside(env!("CARGO_MANIFEST_DIR"))?.suite(WEB_TESTS)
}

/// The tests that a run reads from `root`, if they are paredros's and unchanged.
pub(crate) fn announce(root: &Path) -> Option<SuiteRan> {
    let ran = web_tests().and_then(|suite| {
        let same = |path: &Path| std::fs::canonicalize(path).ok();
        if same(suite.folder()) == same(root) {
            SuiteRan::of(&suite)
        } else {
            Err(paredros::Error(
                "it is not the copy in paredros".to_string(),
            ))
        }
    });
    match ran {
        Ok(ran) => {
            eprintln!("web tests: {}, upstream {}", root.display(), ran.commit);
            Some(ran)
        },
        Err(error) => {
            eprintln!(
                "web tests: {}, so results name no commit: {error}",
                root.display()
            );
            None
        },
    }
}

pub(crate) fn graphics(adapter: &wgpu::Adapter) -> String {
    let info = adapter.get_info();
    let driver = if info.driver_info.is_empty() {
        &info.driver
    } else {
        &info.driver_info
    };
    paredros::graphics(&format!("{:?}", info.backend), &info.name, driver)
}
