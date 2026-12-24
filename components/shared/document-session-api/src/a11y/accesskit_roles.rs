use accesskit::{Node, Role};

use super::DocumentA11yRole;

pub fn accesskit_role(role: DocumentA11yRole, multiline: bool) -> Role {
    match role {
        DocumentA11yRole::TextField if multiline => Role::MultilineTextInput,
        _ => role.native(),
    }
}

pub fn accesskit_role_token(role: Role) -> Option<&'static str> {
    Some(match role {
        Role::MultilineTextInput | Role::PasswordInput => "textbox",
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
