// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::test_support::make_device_with_features;
use super::*;
use webgl_api::{Command, QueryCommand, Reply};

#[test]
fn transform_feedback_query_without_capture_reports_zero_only_after_checkpoint() {
    const TF: u32 = 0x8c88;
    const OCCLUSION: u32 = 0x8c2f;
    const CONSERVATIVE: u32 = 0x8d6a;
    const CURRENT: u32 = 0x8865;
    const RESULT: u32 = 0x8866;
    const AVAILABLE: u32 = 0x8867;
    // A parallel test polling the same device can still be running its
    // callbacks when our finish returns. This test observes that exact boundary.
    let (device, queue) = make_device_with_features(wgpu::Features::empty());
    let mut ctx =
        WebGlContext::from_wgpu_handles(device, queue, WebGlCanvasDescriptor::new(4, 4)).unwrap();
    let create = Command::Query(QueryCommand::Create);
    assert_eq!(ctx.dispatch(create), Reply::Null);
    assert_eq!(ctx.get_error(), WebGlError::InvalidOperation);
    ctx.profile = Profile::WebGl2;
    let mut create = || {
        let Reply::Object(id) = ctx.dispatch(Command::Query(QueryCommand::Create)) else {
            panic!("missing query")
        };
        id
    };
    let tf = create();
    let visible = create();
    let query = |command| Command::Query(command);
    let current = |target| {
        query(QueryCommand::Current {
            target,
            pname: CURRENT,
        })
    };
    let parameter = |query_id, pname| {
        query(QueryCommand::Parameter {
            query: query_id,
            pname,
        })
    };
    let begin = |target, id| query(QueryCommand::Begin { target, query: id });
    let end = |target| query(QueryCommand::End { target });

    ctx.record_transform_feedback_primitives(5); // No query is active.
    assert_eq!(ctx.dispatch(begin(TF, tf)), Reply::None);
    assert_eq!(ctx.dispatch(begin(OCCLUSION, visible)), Reply::None);
    assert_eq!(ctx.dispatch(current(TF)), Reply::Object(tf));
    assert_eq!(ctx.dispatch(current(CONSERVATIVE)), Reply::Null);
    assert_eq!(ctx.dispatch(end(CONSERVATIVE)), Reply::Null);
    assert_eq!(ctx.get_error(), WebGlError::InvalidOperation);
    assert_eq!(ctx.dispatch(current(OCCLUSION)), Reply::Object(visible));
    assert_eq!(ctx.dispatch(parameter(tf, AVAILABLE)), Reply::Null);
    assert_eq!(ctx.get_error(), WebGlError::InvalidOperation);
    assert_eq!(ctx.dispatch(end(OCCLUSION)), Reply::None);
    assert_eq!(ctx.dispatch(end(TF)), Reply::None);
    assert_eq!(ctx.dispatch(Command::Finish), Reply::None);
    assert_eq!(ctx.dispatch(parameter(tf, AVAILABLE)), Reply::Bool(false));
    assert_eq!(
        ctx.dispatch(parameter(visible, AVAILABLE)),
        Reply::Bool(false)
    );
    assert_eq!(
        ctx.dispatch(Command::PublishCompletions),
        Reply::Bool(false)
    );
    assert_eq!(ctx.dispatch(parameter(tf, AVAILABLE)), Reply::Bool(true));
    assert_eq!(ctx.dispatch(parameter(tf, RESULT)), Reply::Int(0));
    assert_eq!(ctx.dispatch(parameter(visible, RESULT)), Reply::Int(0));

    assert_eq!(ctx.dispatch(begin(TF, tf)), Reply::None);
    ctx.dispatch(Command::Delete {
        kind: ObjectKind::Query,
        object: tf,
    });
    assert_eq!(ctx.dispatch(current(TF)), Reply::Null);
    assert_eq!(ctx.dispatch(begin(TF, tf)), Reply::Null);
    assert_eq!(ctx.get_error(), WebGlError::InvalidOperation);
    assert_eq!(ctx.dispatch(current(OCCLUSION)), Reply::Null);
    assert_eq!(ctx.get_error(), WebGlError::NoError);
}
