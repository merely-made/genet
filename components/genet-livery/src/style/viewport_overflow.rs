use std::borrow::Cow;

use livery::values::{Display, Overflow};

use super::*;
use crate::principal_flow::{document_element, html_body};

pub(super) type ViewportOverflow<Id> = (Id, [Overflow; 2]);

impl<Id: Eq + Hash> StylePlane<Id> {
    pub(crate) fn viewport_overflow(&self) -> Option<[Overflow; 2]> {
        self.viewport_overflow.as_ref().map(|(_, own)| *own)
    }

    pub fn viewport_scroll_axes(&self) -> (bool, bool) {
        let scrolls = |overflow| !matches!(overflow, Overflow::Hidden | Overflow::Clip);
        self.viewport_overflow()
            .map_or((true, true), |[x, y]| (scrolls(x), scrolls(y)))
    }

    pub(super) fn as_computed(&self, id: Id) -> Option<Cow<'_, ComputedValues>> {
        let mut values = Cow::Borrowed(self.values.get(&id)?);
        if let Some(own) = self.own_display.get(&id) {
            values.to_mut().display = own.computed;
        }
        if let Some((_, own)) = self
            .viewport_overflow
            .as_ref()
            .filter(|(giver, _)| *giver == id)
        {
            let values = values.to_mut();
            [values.overflow_x, values.overflow_y] = *own;
        }
        Some(values)
    }

    pub(crate) fn original_display(&self, id: Id) -> Option<Display> {
        self.own_display
            .get(&id)
            .map(|d| d.original)
            .or_else(|| self.values.get(&id).map(|v| v.display))
    }

    pub(super) fn keep_own_display(&mut self, id: Id, own: Option<own_display::Adjustment>) {
        match own {
            Some(own) => self.own_display.insert(id, own),
            None => self.own_display.remove(&id),
        };
    }

    pub(crate) fn computed_of(
        &self,
        (id, pseudo): StyleTarget<Id>,
    ) -> Option<Cow<'_, ComputedValues>> {
        match pseudo {
            None => self.as_computed(id),
            Some(pseudo) => self.generated_style(id, pseudo).map(Cow::Borrowed),
        }
    }
}

impl<Id: Copy + Eq + Hash> StylePlane<Id> {
    pub(crate) fn give_overflow_to_viewport<D: LayoutDom<NodeId = Id>>(&mut self, dom: &D) {
        self.take_overflow_back();
        self.viewport_overflow = overflow_source(dom, self).and_then(|source| {
            let style = self.values.get_mut(&source)?;
            let own = [style.overflow_x, style.overflow_y];
            [style.overflow_x, style.overflow_y] = [Overflow::Visible; 2];
            Some((source, own))
        });
        self.invalidate_used_colors();
    }

    pub(crate) fn take_overflow_back(&mut self) -> Option<Id> {
        let (source, own) = self.viewport_overflow.take()?;
        if let Some(style) = self.values.get_mut(&source) {
            [style.overflow_x, style.overflow_y] = own;
        }
        Some(source)
    }

    pub(crate) fn overflow_giver(&self) -> Option<Id> {
        self.viewport_overflow.map(|(source, _)| source)
    }

    pub(super) fn viewport_overflow_after(
        &self,
        next: &Self,
    ) -> Option<Option<ViewportOverflow<Id>>> {
        (self.viewport_overflow != next.viewport_overflow).then_some(next.viewport_overflow)
    }
}

fn overflow_source<D>(dom: &D, styles: &StylePlane<D::NodeId>) -> Option<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let propagates = |style: &ComputedValues| {
        style.overflow_x != Overflow::Visible || style.overflow_y != Overflow::Visible
    };
    let root = document_element(dom)?;
    let root_style = styles.get(root)?;
    if root_style.display == Display::None {
        return None;
    }
    if propagates(root_style) {
        return Some(root);
    }
    let uncontained = |style| !crate::box_tree::used_containment(style, false).is_active();
    if !uncontained(root_style) {
        return None;
    }
    let body = html_body(dom, root)?;
    let style = styles.get(body)?;
    (style.display != Display::None && uncontained(style) && propagates(style)).then_some(body)
}

#[cfg(test)]
mod tests {
    use genet_static_dom::StaticDocument;

    use super::*;

    #[test]
    fn only_the_first_body_gives_its_overflow_and_only_with_a_box() {
        let dom = StaticDocument::parse_xml(
            "<html xmlns='http://www.w3.org/1999/xhtml'><body class='first'/><body/></html>",
        );
        let styles = |css: &str| {
            resolve_styles(
                &dom,
                &StyleSet::cambium(&["body { overflow: hidden }", css]),
                &Device::screen(800.0, 600.0),
                &InteractionStates::default(),
            )
        };
        let first = html_body(&dom, document_element(&dom).unwrap());
        assert_eq!(styles("").overflow_giver(), first);
        assert_eq!(styles(".first { display: none }").overflow_giver(), None);
        assert_eq!(
            styles(".first { overflow: visible }").overflow_giver(),
            None
        );
    }

    fn page(css: &str) -> (StaticDocument, StylePlane<genet_static_dom::StaticNodeId>) {
        let dom = StaticDocument::parse("<html><body><p>text</p></body></html>");
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[css]),
            &Device::screen(800.0, 600.0),
            &InteractionStates::default(),
        );
        (dom, styles)
    }

    #[test]
    fn the_viewport_scrolls_unless_the_page_hides_what_overflows() {
        for (css, axes) in [
            ("", (true, true)),
            ("html { overflow: auto; }", (true, true)),
            ("html { overflow: hidden; }", (false, false)),
            ("html { overflow: clip; }", (false, false)),
            ("body { overflow-y: hidden; }", (true, false)),
            (
                "html { overflow: scroll; } body { overflow: hidden; }",
                (true, true),
            ),
        ] {
            assert_eq!(page(css).1.viewport_scroll_axes(), axes, "{css}");
        }
    }

    fn giver(css: &str) -> (Option<&'static str>, Overflow) {
        let (dom, styles) = page(css);
        let root = document_element(&dom).unwrap();
        let body = html_body(&dom, root).unwrap();
        let giver = styles
            .overflow_giver()
            .map(|id| if id == root { "html" } else { "body" });
        (giver, styles.get(body).unwrap().overflow_y)
    }

    #[test]
    fn viewport_takes_overflow_from_root_then_body() {
        for (css, expected) in [
            ("", (None, Overflow::Visible)),
            (
                "body { overflow: hidden; }",
                (Some("body"), Overflow::Visible),
            ),
            (
                "html { overflow: auto; } body { overflow: hidden; }",
                (Some("html"), Overflow::Hidden),
            ),
            (
                "html { contain: paint; } body { overflow: hidden; }",
                (None, Overflow::Hidden),
            ),
            (
                "body { overflow: hidden; display: none; }",
                (None, Overflow::Hidden),
            ),
        ] {
            assert_eq!(giver(css), expected, "{css}");
        }
    }
}
