use super::*;
use document_session_api::{DocumentA11yRole, DocumentIssue};

#[test]
fn retained_click_resolution_checks_revision_action_and_geometry_without_input() {
    let request = SessionSpawnRequest::new("https://held.test/start")
        .with_body(r#"<base href="/section/"><a href="next">Next</a>"#)
        .with_viewport(320, 200);
    let mut session = LiverySessionEngine::new(NoFetch).spawn(&request).unwrap();
    assert_eq!(
        session.resolve_click(1, DocumentA11yNodeId::new(1)),
        Err(DocumentIssue::GeometryPending)
    );
    session.frame(320, 200);
    let tree = session.accessibility_projection().unwrap();
    let revision = tree.revision();
    let link = tree
        .nodes()
        .iter()
        .find(|node| node.role == DocumentA11yRole::Link)
        .unwrap();
    assert_eq!(
        session.resolve_click(revision + 1, tree.root()),
        Err(DocumentIssue::TargetChanged)
    );
    assert_eq!(
        session.resolve_click(revision, DocumentA11yNodeId::new(u64::MAX)),
        Err(DocumentIssue::TargetChanged)
    );
    assert!(matches!(
        session.resolve_click(revision, tree.root()),
        Err(DocumentIssue::ActionUnavailable(_))
    ));
    let point = session.resolve_click(revision, link.id).unwrap();
    assert_eq!(Some(point), session.accessibility_click_target(link.id));
    assert_eq!(session.accessibility_projection().unwrap(), tree);
    assert_eq!(
        session.navigation_target("next".into()),
        "https://held.test/section/next"
    );
}
