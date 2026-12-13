// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

#![cfg(feature = "livery")]

use std::{cell::RefCell, rc::Rc};

use document_session_api::authoring_stylesheet::{
    AuthorStylesheetEditing, AuthorStylesheetKey, StylesheetEditRefusal,
};
use document_session_api::{DocumentSession, SessionClick, SessionEngine, SessionSpawnRequest};
use genet_documents::{LiveryDocumentSession, LiverySessionEngine};
use genet_events::{InvokeResult, TraceEntry};
use genet_host_api::ResourceFetcher;
use genet_scripted_dom::NodeId;
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use netrender::Scene;

#[derive(Clone)]
struct Fetch;

impl ResourceFetcher for Fetch {
    fn fetch(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }

    fn fetch_request(
        &self,
        _: &genet_host_api::ResourceRequest,
    ) -> Option<genet_host_api::ResourceFetchResponse> {
        None
    }
}

fn mount(html: &str) -> Box<dyn DocumentSession<Scene>> {
    let source = format!(
        "<!doctype html><style>body{{margin:0}} input,button{{display:block;width:140px;height:28px;margin:6px}}</style>{html}"
    );
    let mut session = LiverySessionEngine::new(Fetch)
        .spawn(
            &SessionSpawnRequest::new("https://example.test/form")
                .with_body(source)
                .with_viewport(320, 240),
        )
        .expect("Livery session");
    session.frame(320, 240);
    session
}

fn livery(session: &mut dyn DocumentSession<Scene>) -> &mut LiveryDocumentSession {
    session.as_any().downcast_mut().expect("Livery document")
}

fn find(session: &LiveryDocumentSession, id: &str) -> NodeId {
    let dom = session.document().dom();
    let mut pending = vec![dom.document()];
    while let Some(node) = pending.pop() {
        if dom
            .attribute(node, &Namespace::default(), &LocalName::from("id"))
            .is_some_and(|value| value == id)
        {
            return node;
        }
        pending.extend(dom.dom_children(node));
    }
    panic!("fixture element {id} missing")
}

fn position(session: &LiveryDocumentSession, node: NodeId) -> (f32, f32) {
    let [x, y, w, h] = session
        .document()
        .fragment_rect(node)
        .expect("painted control");
    (x + w * 0.5, y + h * 0.5)
}

#[test]
fn source_backed_mount_checks_revision_prediction_and_parks_region_on_remove() {
    use document_session_api::source_revisions::*;

    let html = "<!doctype html><html><head></head><body><main><section id=owned><div id=region>préserve</div></section><aside id=lot></aside></main></body></html>";
    let source = SourceDocumentRevision {
        file: SourceFileKey(30),
        revision: SourceRevision(5),
    };
    let mut session = LiverySessionEngine::new(Fetch)
        .spawn(
            &SessionSpawnRequest::new("file:///frame.html")
                .with_body(html)
                .with_source_revision(source)
                .with_viewport(320, 240),
        )
        .unwrap();
    let names = livery(session.as_mut());
    let (owned, region, lot) = (
        find(names, "owned"),
        find(names, "region"),
        find(names, "lot"),
    );
    let text = names.document().dom().dom_children(region).next().unwrap();
    let caret = document_session_api::authoring_reads::DomTextPosition {
        node: text.raw(),
        byte: 2,
    };
    session.frame(320, 240);
    let guide = session.authoring_reads().unwrap();
    let quad = guide.caret_quad(caret).unwrap();
    let hit = guide
        .text_position_at_point([
            (quad[0][0] + quad[3][0]) * 0.5,
            (quad[0][1] + quad[3][1]) * 0.5,
        ])
        .unwrap();
    assert_eq!(hit, caret);
    let start = html.find("<section").unwrap();
    let end = html.find("<aside").unwrap();
    let patch = Patch {
        file: source.file,
        base: source.revision,
        splices: vec![Splice {
            bytes: start..end,
            expect: html.as_bytes()[start..end].into(),
            replace: Box::new([]),
        }],
    };
    let opening = "<aside id=lot>".len();
    let carried = [CarriedSourcePiece {
        base: end..end + opening,
        candidate: start..start + opening,
    }];
    let editing = session
        .source_revision_editing()
        .expect("source mount capability");
    let stamp = editing.source_revision();
    assert_eq!(stamp.source, source);
    let source_caret = editing
        .source_text_position(hit)
        .expect("source byte from depicted caret");
    assert_eq!(source_caret.byte, html.find("préserve").unwrap() + 2);
    assert_eq!(
        editing.dom_text_position(text.raw(), &source_caret),
        Some(caret)
    );
    let split = source_caret.byte + 1;
    let broken = Patch {
        file: source.file,
        base: source.revision,
        splices: vec![Splice {
            bytes: split..split,
            expect: Box::new([]),
            replace: Box::from([b'!']),
        }],
    };
    assert!(matches!(
        editing.reconcile_source(
            DocumentSourceEdit {
                expected: stamp,
                revision: SourceRevision(6),
                patch: &broken,
                carried: &[]
            },
            Some(&[]),
            &mut |_, _| unreachable!()
        ),
        Err(SourceEditRefusal::Patch(PatchError::InvalidBoundary { .. }))
    ));
    let edit = |expected| DocumentSourceEdit {
        expected,
        revision: SourceRevision(6),
        patch: &patch,
        carried: &carried,
    };
    assert!(matches!(
        editing.reconcile_source(
            edit(MountedSourceRevision {
                mount: stamp.mount + 1,
                ..stamp
            }),
            None,
            &mut |_, _| unreachable!()
        ),
        Err(SourceEditRefusal::StaleMount)
    ));
    assert!(matches!(
        editing.reconcile_source(edit(stamp), Some(&[]), &mut |_, _| unreachable!()),
        Err(SourceEditRefusal::PredictionMismatch)
    ));
    let mut parked = false;
    let result = editing
        .reconcile_source(
            edit(stamp),
            Some(&[SourceTreeChange::Remove(SourceTarget::Node(owned.raw()))]),
            &mut |node, removal| {
                assert_eq!(node, owned.raw());
                parked = removal.park(region.raw(), lot.raw());
            },
        )
        .unwrap();
    assert!(parked);
    assert_eq!(result.applied.len(), 1);
    assert!(result.skipped.is_empty());
    assert_eq!(editing.source_revision().source.revision, SourceRevision(6));
    assert_eq!(editing.dom_text_position(text.raw(), &source_caret), None);
    assert!(matches!(
        editing.reconcile_source(edit(stamp), None, &mut |_, _| unreachable!()),
        Err(SourceEditRefusal::StaleRevision)
    ));
    assert_eq!(
        livery(session.as_mut()).document().dom().parent(region),
        Some(lot)
    );
}

#[test]
fn source_declarations_bind_retarget_and_unbind_with_owner_resolution() {
    use genet_scripted_dom::{
        ScriptedDom,
        source_reconcile::{ParsedRevision, SourceReconciler},
    };

    let initial = "<form id=form data-handlers=first><button id=button data-on-click=accept>OK</button></form>";
    let mut mounted = mount(initial);
    let session = livery(mounted.as_mut());
    let button = find(session, "button");
    let initial_callback = Rc::new(RefCell::new(Vec::new()));
    let called = initial_callback.clone();
    let trace = session.trace_authored_events();
    let original = session
        .bind_authored_callback(button.raw(), "data-on-click", move |_, _, _| {
            called.borrow_mut().push("first".to_owned());
            (InvokeResult::default(), None)
        })
        .unwrap();

    let revision = |text| ParsedRevision {
        dom: ScriptedDom::from_serialized_document(text),
        facts: Default::default(),
    };
    let previous = revision(initial);
    let html = previous
        .dom
        .dom_children(previous.dom.document())
        .next()
        .unwrap();
    let body = previous.dom.dom_children(html).last().unwrap();
    let form = previous.dom.dom_children(body).next().unwrap();
    let parsed_button = previous.dom.dom_children(form).next().unwrap();
    let mut source = SourceReconciler::new(
        previous,
        [(form, find(session, "form")), (parsed_button, button)].into(),
    );
    let called = initial_callback.clone();
    session.set_authored_callback_resolver(move |_, decl| {
        let module = decl.module.as_deref()?;
        if module != "replacement" {
            return None;
        }
        let label = format!("{module}:{}", decl.entry);
        let called = called.clone();
        Some(Box::new(move |_, _, _| {
            called.borrow_mut().push(label.clone());
            (InvokeResult::default(), None)
        }))
    });
    session
        .dispatch_authored_action(button.raw(), "click", &[])
        .unwrap();
    session.reconcile_source_revision(&mut source,
        revision("<form id=form data-handlers=replacement><button id=button data-oncapture-click=before data-on-click=accept>OK</button></form>"),
        None, |_, _| {}).unwrap();
    session
        .dispatch_authored_action(button.raw(), "click", &[])
        .unwrap();
    session.reconcile_source_revision(&mut source,
        revision("<form id=form data-handlers=unapproved><button id=button data-oncapture-click=before>OK</button></form>"),
        None, |_, _| {}).unwrap();
    session
        .dispatch_authored_action(button.raw(), "click", &[])
        .unwrap();
    assert_eq!(
        *initial_callback.borrow(),
        ["first", "replacement:before", "replacement:accept"]
    );
    let retained = trace
        .entries()
        .into_iter()
        .filter_map(|entry| {
            if let TraceEntry::Call(call) = entry {
                (call.token == original.token).then_some(call.generation.unwrap())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(retained, [1, 2]);
}

#[test]
fn authored_capture_and_bubble_run_before_deferred_work_and_native_submit() {
    let mut mounted = mount(
        "<form id=form data-handlers=checkout data-oncapture-click=cap data-on-click=parent data-on-submit=submit action=/send><button id=button data-on-click=press>Submit</button></form>",
    );
    let session = livery(mounted.as_mut());
    let (form, button) = (find(session, "form"), find(session, "button"));
    let log = Rc::new(RefCell::new(Vec::new()));
    for (attr, entry) in [
        ("data-oncapture-click", "capture"),
        ("data-on-click", "parent"),
        ("data-on-submit", "submit"),
    ] {
        let log = log.clone();
        session
            .bind_authored_callback(form.raw(), attr, move |_, _, _| {
                log.borrow_mut().push(entry);
                (InvokeResult::default(), None)
            })
            .unwrap();
    }
    let listener = log.clone();
    session
        .bind_authored_callback(button.raw(), "data-on-click", move |_, _, _| {
            listener.borrow_mut().push("button");
            let work = listener.clone();
            (
                InvokeResult {
                    stop_propagation: true,
                    ..Default::default()
                },
                Some(Box::new(move |_| work.borrow_mut().push("work"))),
            )
        })
        .unwrap();
    let trace = session.trace_authored_events();
    let (x, y) = position(session, button);
    assert!(matches!(session.click_at(x, y), SessionClick::Submit(_)));
    assert_eq!(*log.borrow(), ["capture", "button", "work", "submit"]);
    assert!(
        trace
            .entries()
            .iter()
            .any(|record| matches!(record, TraceEntry::Activation { .. }))
    );
}

#[test]
fn authored_cancel_restores_pre_activation_and_prevents_a_text_write() {
    let mut mounted = mount(
        "<div data-handlers=edit><input type=checkbox id=check checked data-on-click=cancel><input id=editor value=before data-on-beforeinput=cancel></div>",
    );
    let session = livery(mounted.as_mut());
    let (check, editor) = (find(session, "check"), find(session, "editor"));
    for (node, attr) in [(check, "data-on-click"), (editor, "data-on-beforeinput")] {
        session
            .bind_authored_callback(node.raw(), attr, |_, _, _| {
                (
                    InvokeResult {
                        canceled: true,
                        ..Default::default()
                    },
                    None,
                )
            })
            .unwrap();
    }
    let old_checked = session.document().dom().form_control_clone_state(check);
    let (x, y) = position(session, check);
    assert!(matches!(session.click_at(x, y), SessionClick::Handled));
    assert_eq!(
        session.document().dom().form_control_clone_state(check),
        old_checked
    );
    let (x, y) = position(session, editor);
    session.click_at(x, y);
    assert!(session.text_input("changed"));
    assert_eq!(
        session
            .document()
            .dom()
            .form_control_editing_value(editor)
            .unwrap()
            .value,
        "before"
    );
}

#[test]
fn invalid_live_sheet_keeps_last_good_style_and_valid_edit_preserves_focus_and_value() {
    let mut mounted =
        mount("<style id=theme>#editor { color: red }</style><input id=editor value=before>");
    let session = livery(mounted.as_mut());
    let (theme, editor) = (find(session, "theme"), find(session, "editor"));
    let original = session
        .document()
        .computed_style(editor, "color")
        .expect("initial style");
    let sheet = session
        .document()
        .style_set()
        .resolved_author_sheets()
        .into_iter()
        .find(|sheet| sheet.owner_node == Some(theme.raw()))
        .expect("the inline sheet is admitted");
    let key = AuthorStylesheetKey {
        sheet_id: sheet.sheet_id,
        owner_node: sheet.owner_node,
    };
    let (x, y) = position(session, editor);
    session.click_at(x, y);
    assert!(session.text_input("dirty"));
    let edited = session
        .document()
        .dom()
        .form_control_editing_value(editor)
        .unwrap()
        .value;
    assert_ne!(edited, "before");
    assert!(matches!(
        session.replace_author_stylesheet(key, "#editor { color: 'unterminated }"),
        Err(StylesheetEditRefusal::InvalidDraft(_))
    ));
    session.frame(320, 240);
    assert_eq!(
        session
            .document()
            .computed_style(editor, "color")
            .as_deref(),
        Some(original.as_str())
    );
    assert_eq!(
        session.replace_author_stylesheet(key, "#editor { color: blue }"),
        Ok(true)
    );
    session.frame(320, 240);
    assert_ne!(
        session.document().computed_style(editor, "color"),
        Some(original)
    );
    assert_eq!(
        session
            .document()
            .dom()
            .form_control_editing_value(editor)
            .unwrap()
            .value,
        edited
    );
    assert!(session.editable_focus());
}
