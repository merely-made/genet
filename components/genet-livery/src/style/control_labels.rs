use layout_dom_api::{FormControl, control_label, option_label, select_options};
use livery::values::{Display, Length, LengthPercentage, Size, TextWrapMode, WhiteSpaceCollapse};

use super::{
    walk::{Inherited, Walk},
    *,
};

const MEASURED_OPTIONS: usize = 4;

impl<D, P> Walk<'_, D, P>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    P: PresentationalHintProvider<D::NodeId>,
{
    /// Writes the text inside a control as its generated text. The least width of a drop-down's
    /// text is that of its widest option.
    pub(super) fn control_label(&mut self, id: D::NodeId, inherited: Inherited<'_>) {
        let Some(control) = inherited
            .style
            .filter(|style| style.display != Display::None)
        else {
            return;
        };
        let Some(text) = control_label(self.dom(), id) else {
            return;
        };
        let (mut style, ..) = cascade_reporting_logical_properties(
            Some(control),
            inherited.custom,
            &[],
            &[],
            self.plane.color_context,
        );
        style.white_space_collapse = WhiteSpaceCollapse::Preserve;
        style.text_wrap_mode = TextWrapMode::Nowrap;
        if FormControl::of(self.dom(), id) == Some(FormControl::DropDown) {
            let width = self.widest_option(id, &style);
            style.min_width = Size::Value(LengthPercentage::Length(Length::px(width)));
        }
        let before = (id, buckram::PseudoElement::Before);
        self.plane.generated.insert(before, (style, text));
        let after = (id, buckram::PseudoElement::After);
        self.plane.generated.remove(&after);
    }

    fn widest_option(&mut self, select: D::NodeId, style: &ComputedValues) -> f32 {
        let dom = self.dom();
        let mut labels: Vec<_> = select_options(dom, select)
            .map(|option| option_label(dom, option))
            .collect();
        labels.sort_by_key(|label| std::cmp::Reverse(label.chars().count()));
        labels.truncate(MEASURED_OPTIONS);
        match self.text_system() {
            Some(text) => labels
                .iter()
                .map(|label| text.line_width(label, style))
                .fold(0.0, f32::max),
            None => {
                let letters = labels.first().map_or(0, |label| label.chars().count());
                letters as f32 * crate::paint::used_font_size(style) * 0.5
            },
        }
    }
}
