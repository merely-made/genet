// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Linked stylesheets and the fonts they name, for the testharness rendering
//! session, read from the same resource route the page's scripts load from.

use genet_host_api::{ResourceFetchResponse, ResourceFetcher, ResourceRequest};
use script_runtime_api::ScriptResourceLoader;

const FONT_EXTENSIONS: [&str; 4] = [".ttf", ".otf", ".woff", ".woff2"];

/// Fetches stylesheets (linked sheets and their `@import`s) and font files
/// through a page's script resource route. Images stay unfetched, so this
/// route changes style and text metrics only.
pub(crate) struct StylesheetRoute(pub(crate) Option<Box<dyn ScriptResourceLoader>>);

impl ResourceFetcher for StylesheetRoute {
    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        let route = self.0.as_ref()?;
        let path = url
            .split(['#', '?'])
            .next()
            .unwrap_or(url)
            .to_ascii_lowercase();
        if path.ends_with(".css") {
            return route
                .load_bytes(url)
                .or_else(|| route.load(url).map(String::into_bytes));
        }
        if FONT_EXTENSIONS
            .iter()
            .any(|extension| path.ends_with(extension))
        {
            return route.load_bytes(url);
        }
        None
    }

    fn fetch_request(&self, _request: &ResourceRequest) -> Option<ResourceFetchResponse> {
        None
    }
}

/// Server mode's sheet route: a GET against `wpt serve`, relative to the
/// document. Text only, so fonts stay unfetched there.
#[cfg(feature = "netfetch")]
pub(crate) struct ServerSheets(pub(crate) String);

#[cfg(feature = "netfetch")]
impl ScriptResourceLoader for ServerSheets {
    fn load(&self, url: &str) -> Option<String> {
        let absolute = url::Url::parse(&self.0).ok()?.join(url).ok()?;
        crate::net::http_get(absolute.as_str())
    }
}
