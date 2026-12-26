use document_session_api::*;

struct Limited;
impl DocumentSession<()> for Limited {
    fn content_revision(&self) -> Option<u64> {
        Some(12)
    }
    fn frame(&mut self, _: u32, _: u32) {}
    fn scroll_by(&mut self, _: f32, _: f32) -> bool {
        false
    }
    fn scroll_for_key(&mut self, _: SessionScrollKey) -> bool {
        false
    }
    fn click_at(&mut self, _: f32, _: f32) -> SessionClick {
        unreachable!()
    }
    fn links(&self) -> Vec<SessionLink> {
        vec![]
    }
    fn as_any_ref(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[test]
fn default_field_is_unexamined_and_rejects_superseded_reads() {
    let session: &dyn DocumentSession<()> = &Limited;
    let field = InspectionField::Headings;
    assert_eq!(
        session.inspect_field(field, 11),
        Err(DocumentIssue::ContentChanged)
    );
    let omitted = session.inspect_field(field, 12).unwrap();
    assert_eq!(
        omitted,
        Inspection::Headings {
            revision: 12,
            coverage: Coverage::Unavailable(InspectionLimit::FieldNotExposed)
        }
    );
    let empty = Inspection::Headings {
        revision: 12,
        coverage: Coverage::Complete(vec![]),
    };
    let unfinished = Inspection::Headings {
        revision: 12,
        coverage: Coverage::Partial(vec![], InspectionLimit::IncompleteSource),
    };
    assert_ne!(omitted, empty);
    assert_ne!(unfinished, empty);
    assert_ne!(unfinished, omitted);
    for answer in [omitted, empty, unfinished] {
        assert_eq!(answer.field(), field);
        assert_eq!(answer.revision(), 12);
    }
}

#[test]
fn an_unknown_click_point_does_not_imply_pending_layout_or_a_stale_target() {
    assert!(matches!(
        Limited.resolve_click(1, DocumentA11yNodeId::new(1)),
        Err(DocumentIssue::Failed(_))
    ));
    let hit = DocumentA11yClickTarget {
        revision: 9,
        point: DocumentA11yPoint { x: 1., y: 2. },
    };
    assert_eq!(hit.checked(8), Err(DocumentIssue::TargetChanged));
}
