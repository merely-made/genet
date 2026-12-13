// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

#![cfg(feature = "scripted")]

use document_session_api::{
    DocumentSession, SessionEngine, SessionSpawnRequest, session_engine::HostTarget,
    source_revisions::*,
};
use genet_documents::{ScriptedDocumentSession, ScriptedSessionEngine};
use genet_events::{InvokeResult, Owner, TraceEntry};
use genet_scripted::LiveryScriptedDocument;
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, QualName};
use script_engine_api::ScriptEngine;

#[derive(Clone)]
struct NoFetch;

impl genet_host_api::ResourceFetcher for NoFetch {
    fn fetch(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn fetch_request(
        &self,
        _: &genet_host_api::ResourceRequest,
    ) -> Option<genet_host_api::ResourceFetchResponse> {
        None
    }
}

fn source_revision_preserves_live_script_state<E: ScriptEngine + 'static>() {
    let html = "<!doctype html><html><head></head><body><input id=editor class=source title=before value=default>\
        <script>globalThis.ran = 'initial'; const editor = document.getElementById('editor');\
        editor.className = 'handler'; editor.value = 'dirty'; globalThis.log = [];\
        new MutationObserver(records => log.push(records[0].attributeName)).observe(editor, {attributes:true});\
        </script></body></html>";
    let original = SourceDocumentRevision {
        file: SourceFileKey(51),
        revision: SourceRevision(1),
    };
    let mut session = ScriptedSessionEngine::<E, _>::new("test.scripted", NoFetch)
        .spawn(
            &SessionSpawnRequest::new("file:///scripted.html")
                .with_body(html)
                .with_source_revision(original),
        )
        .unwrap();
    let changes = [
        ("class=source", "class=draft"),
        ("title=before", "title=after"),
        ("'initial'", "'changed'"),
    ];
    let splices = changes
        .into_iter()
        .map(|(old, new)| {
            let start = html.find(old).unwrap();
            Splice {
                bytes: start..start + old.len(),
                expect: old.as_bytes().into(),
                replace: new.as_bytes().into(),
            }
        })
        .collect();
    let patch = Patch {
        file: original.file,
        base: original.revision,
        splices,
    };
    let editing = session
        .source_revision_editing()
        .expect("source-backed scripted session");
    let result = editing
        .reconcile_source(
            DocumentSourceEdit {
                expected: editing.source_revision(),
                revision: SourceRevision(2),
                patch: &patch,
                carried: &[],
            },
            None,
            &mut |_, _| unreachable!(),
        )
        .unwrap();
    assert_eq!(result.applied.len(), 2);
    assert!(
        matches!(&result.skipped[..], [(SourceTreeChange::Attribute { name, .. }, SourceChangeSkip::ScriptChangedField)] if name == "class")
    );
    let session = session
        .as_any()
        .downcast_mut::<ScriptedDocumentSession<E>>()
        .unwrap();
    let live = session
        .document_mut()
        .evaluate_to_string(
            "[editor.className, editor.title, editor.value, ran, log.join(',')].join('/')",
        )
        .unwrap();
    assert_eq!(live, "handler/after/dirty/initial/title");
}

fn foreign_listener_obeys_native_dispatch<E: ScriptEngine + 'static>() {
    let html = "<!doctype html><style>input { width:80px;height:32px }</style>\
        <form data-handlers=edit action=/submit><input id=check type=submit data-oncapture-click=resolve></form>";
    let document = LiveryScriptedDocument::<E>::parse(html).unwrap();
    let mut session = ScriptedDocumentSession::new(document);
    let node = session.document_mut().with_dom(|dom| {
        let mut pending = vec![dom.document()];
        loop {
            let node = pending.pop().expect("checkbox is connected");
            if dom.attribute(node, &Namespace::default(), &LocalName::from("id")) == Some("check") {
                break node;
            }
            pending.extend(dom.dom_children(node));
        }
    });
    session
        .bind_authored_callback(node.raw(), "data-oncapture-click", move |event, target| {
            assert_eq!(event, "click");
            assert_eq!(target, HostTarget::Node(node.raw()));
            let handler = move |dom: &mut genet_scripted_dom::ScriptedDom| {
                dom.set_attribute(
                    node,
                    QualName::new(None, Namespace::default(), LocalName::from("data-after")),
                    "applied",
                );
            };
            (
                InvokeResult {
                    canceled: true,
                    ..Default::default()
                },
                Some(Box::new(handler)),
            )
        })
        .unwrap();
    session.document_mut().evaluate(r#"
        globalThis.check = document.getElementById('check');
        globalThis.log = [];
        check.addEventListener('click', e => log.push([e.defaultPrevented, check.hasAttribute('data-after')].join(':')));
        check.form.addEventListener('submit', () => log.push('submitted'));
        new MutationObserver(rs => log.push(rs[0].attributeName)).observe(check, {attributes:true});
    "#).unwrap();
    let trace = session.trace_authored_events();
    session.frame(320, 240);
    let quad = session.authoring_reads().unwrap().box_quads(node.raw())[0]
        .border
        .unwrap();
    session.click_at(
        (quad[0][0] + quad[2][0]) * 0.5,
        (quad[0][1] + quad[2][1]) * 0.5,
    );
    let log = session
        .document_mut()
        .evaluate_to_string("log.join('/')")
        .unwrap();
    assert_eq!(log, "true:false/data-after");
    let calls: Vec<_> = trace
        .entries()
        .into_iter()
        .filter_map(|entry| match entry {
            TraceEntry::Call(call) => Some((call.owner, call.generation)),
            _ => None,
        })
        .collect();
    assert_eq!(
        calls,
        [(Owner::AUTHORED, Some(1)), (Owner::SCRIPT, Some(1))]
    );
}

#[test]
fn bole_interleaves_and_cancels() {
    foreign_listener_obeys_native_dispatch::<script_engine_boa::BoaEngine>();
}

#[test]
fn bole_source_revision_is_mounted_on_the_live_page() {
    source_revision_preserves_live_script_state::<script_engine_boa::BoaEngine>();
}

#[cfg(genet_vano)]
#[test]
fn vano_interleaves_and_cancels() {
    foreign_listener_obeys_native_dispatch::<script_engine_nova::NovaEngine>();
}

#[cfg(genet_vano)]
#[test]
fn vano_source_revision_is_mounted_on_the_live_page() {
    source_revision_preserves_live_script_state::<script_engine_nova::NovaEngine>();
}
