#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SessionTextInputRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionTextInputState {
    pub element_kind: String,
    pub input_type: String,
    pub input_mode: String,
    pub autocomplete: String,
    pub multiline: bool,
    pub password: bool,
    pub selection_utf16: (u32, u32),
    pub caret: SessionTextInputRect,
}
