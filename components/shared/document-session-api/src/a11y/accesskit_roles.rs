use accesskit::{Node, Role};

use super::{DocumentA11yRole, DocumentA11yState};

pub fn accesskit_role(role: DocumentA11yRole, state: &DocumentA11yState) -> Role {
    match role {
        DocumentA11yRole::TextField if state.secret => Role::PasswordInput,
        DocumentA11yRole::TextField if state.multiline => Role::MultilineTextInput,
        DocumentA11yRole::ComboBox if state.editable => Role::EditableComboBox,
        _ => role.native(),
    }
}

pub fn accesskit_role_token(role: Role) -> Option<&'static str> {
    Some(match role {
        Role::MultilineTextInput | Role::PasswordInput => "textbox",
        Role::EditableComboBox => "combobox",
        Role::Canvas | Role::ColorWell => "img",
        Role::GraphicsDocument => "graphics-document",
        Role::GraphicsObject => "graphics-object",
        Role::GraphicsSymbol => "graphics-symbol",
        _ => return DocumentA11yRole::from_native(role)?.token(),
    })
}

pub fn accesskit_aria_role(role: Role) -> Option<&'static str> {
    match role {
        Role::Window | Role::TextRun | Role::Label => None,
        _ => accesskit_role_token(role),
    }
}

/// What a node is called. Text says itself: AccessKit keeps it in the value.
pub fn accesskit_name(node: &Node) -> Option<&str> {
    match node.role() {
        Role::Label => node.value(),
        _ => node.label(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{DocumentA11yNode, DocumentA11yNodeId, accesskit_node};
    use super::*;

    #[test]
    fn a_field_is_published_by_what_goes_into_it() {
        let field = |secret, multiline| {
            let state = DocumentA11yState {
                secret,
                multiline,
                ..DocumentA11yState::default()
            };
            accesskit_role(DocumentA11yRole::TextField, &state)
        };
        let kinds = [(false, false), (false, true), (true, false), (true, true)];
        let kinds = kinds.map(|(secret, multiline)| field(secret, multiline));
        assert_eq!(
            kinds,
            [
                Role::TextInput,
                Role::MultilineTextInput,
                Role::PasswordInput,
                Role::PasswordInput
            ]
        );
        assert!(kinds.map(accesskit_aria_role) == [Some("textbox"); 4]);
    }

    #[test]
    fn a_combo_box_says_whether_a_person_can_type_in_it() {
        let kinds = [false, true].map(|editable| {
            let state = DocumentA11yState {
                editable,
                ..DocumentA11yState::default()
            };
            accesskit_role(DocumentA11yRole::ComboBox, &state)
        });
        assert_eq!(kinds, [Role::ComboBox, Role::EditableComboBox]);
        assert_eq!(kinds.map(accesskit_aria_role), [Some("combobox"); 2]);
    }

    #[test]
    fn what_is_only_words_is_called_what_it_says() {
        for (role, name, value) in [
            (DocumentA11yRole::Label, None, Some("2")),
            (DocumentA11yRole::Subscript, None, Some("2")),
            (DocumentA11yRole::Superscript, None, Some("2")),
            (DocumentA11yRole::Mark, Some("2"), None),
        ] {
            let node = DocumentA11yNode {
                name: Some("2".into()),
                ..DocumentA11yNode::new(DocumentA11yNodeId::new(1), role)
            };
            let access = accesskit_node(&node, |_| None);
            assert_eq!((access.label(), access.value()), (name, value), "{role:?}");
            assert_eq!(accesskit_name(&access), Some("2"));
        }
    }
}
