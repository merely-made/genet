use std::borrow::Cow;

use livery::values::{Display, Overflow};

use super::*;
use crate::principal_flow::{document_element, html_bodies};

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
        let values = self.values.get(&id)?;
        let Some((_, own)) = (self.viewport_overflow.as_ref()).filter(|(giver, _)| *giver == id)
        else {
            return Some(Cow::Borrowed(values));
        };
        let mut values = values.clone();
        [values.overflow_x, values.overflow_y] = *own;
        Some(Cow::Owned(values))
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
    if root_style.contain.is_active() {
        return None;
    }
    let (body, style) = html_bodies(dom, root)
        .filter_map(|body| Some((body, styles.get(body)?)))
        .find(|(_, style)| style.display != Display::None)?;
    (!style.contain.is_active() && propagates(style)).then_some(body)
}

#[cfg(test)]
mod tests {
    use genet_static_dom::StaticDocument;

    use super::*;
    use crate::principal_flow::html_body;

    #[test]
    fn a_body_that_is_not_displayed_gives_nothing() {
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
        let bodies: Vec<_> = html_bodies(&dom, document_element(&dom).unwrap()).collect();
        assert_eq!(bodies.len(), 2);
        assert_eq!(styles("").overflow_giver(), Some(bodies[0]));
        assert_eq!(
            styles(".first { display: none }").overflow_giver(),
            Some(bodies[1])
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
