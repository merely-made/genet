// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

pub(crate) fn open_stream_begin(host: &mut HostState) {
    let document = host.dom.document();
    let children: Vec<NodeId> = host.dom.dom_children(document).collect();
    for child in children {
        host.dom.remove_child(child);
    }
    // The tree builder caches a handle to the document node at construction, so
    // the *real* arena is parked before `DocumentParser::new`; a handle minted
    // from a placeholder carries the placeholder's document tag and trips the
    // arena's cross-document fence on the first append.
    let cell = Rc::new(RefCell::new(std::mem::replace(
        &mut host.dom,
        ScriptedDom::new(),
    )));
    let parser = DocumentParser::new(ParkedDom(Rc::clone(&cell)), Rc::new(ParserPolicy::new()));
    let parser = if let Some(capture) = host.markup.next_source_capture.take() {
        capture.attach(parser)
    } else {
        parser
    };
    host.dom = std::mem::replace(&mut *cell.borrow_mut(), ScriptedDom::new());
    host.dom.set_parsing(true);
    host.markup.open_stream = Some(OpenStream { cell, parser });
    host.markup.ready_state = ReadyState::Loading;
    host.markup.parsed_body_load = None;
}
