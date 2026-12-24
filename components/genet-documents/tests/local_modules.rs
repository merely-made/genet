#![cfg(feature = "scripted")]

use std::path::{Path, PathBuf};

use genet_documents::LocalFetcher;
use genet_scripted::{LiveryScriptedDocument, ScriptedDocument};
use script_engine_api::ScriptEngine;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let folder =
            std::env::temp_dir().join(format!("genet-local-modules-{name}-{}", std::process::id()));
        for (file, text) in files {
            let path = folder.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn address(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().into()
}

fn a_page_on_disk_loads_its_modules<E: ScriptEngine + 'static>(engine: &str) {
    let folder = Folder::new(
        engine,
        &[
            (
                "index.html",
                "<script type=module src=parts/main.js crossorigin=use-credentials></script>",
            ),
            (
                "parts/main.js",
                "import { word } from '../dep.mjs'; console.log(word + ' ' + import.meta.url);",
            ),
            ("dep.mjs", "export const word = 'loaded';"),
        ],
    );
    let page = folder.0.join("index.html");
    let expected = format!("loaded {}", address(&folder.0.join("parts/main.js")));
    for url in [page.to_str().unwrap().to_owned(), address(&page)] {
        let document = ScriptedDocument::<E>::load(&LocalFetcher, &url).expect(&url);
        assert_eq!(document.console(), [expected.as_str()], "{url}");
        let document = LiveryScriptedDocument::<E>::load(LocalFetcher, &url).expect(&url);
        assert_eq!(document.console(), [expected.as_str()], "{url}");
    }
}

#[test]
fn a_page_on_disk_loads_its_modules_on_boa() {
    a_page_on_disk_loads_its_modules::<script_engine_boa::BoaEngine>("boa");
}

#[cfg(genet_vano)]
#[test]
fn a_page_on_disk_loads_its_modules_on_vano() {
    a_page_on_disk_loads_its_modules::<script_engine_nova::NovaEngine>("vano");
}
