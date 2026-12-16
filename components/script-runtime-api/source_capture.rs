// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use genet_scripted_dom::html_authoring::LiveHtmlSourceCapture;
use script_engine_api::ScriptEngine;

use crate::{ParseReport, ParserScriptLoader, Runtime};

impl<E: ScriptEngine> Runtime<E> {
    /// Opt the normal parser into source observation for this response only.
    /// A later document.open is an inserted stream and owns no file bytes.
    pub fn parse_document_with_source_capture(
        &mut self,
        html: &str,
        loader: &dyn ParserScriptLoader,
        capture: LiveHtmlSourceCapture,
    ) -> Option<ParseReport> {
        if !capture.matches_input(html) {
            return None;
        }
        self.host.borrow_mut().markup.next_source_capture = Some(capture);
        Some(self.parse_document_interleaved(html, loader))
    }
}
