use genet_scripted_dom::html_authoring::LiveHtmlSourceCapture;
use script_engine_api::ScriptEngine;

use crate::{ParseReport, ParserScriptLoader, Runtime};

impl<E: ScriptEngine> Runtime<E> {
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
