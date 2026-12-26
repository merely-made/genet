use layout_dom_api::LayoutDom;
use markup5ever::{LocalName, QualName, ns};

use crate::{NodeId, ScriptedDom};

impl ScriptedDom {
    pub fn has_details_changes(&self) -> bool {
        !self.details_changes.is_empty()
    }

    pub fn take_details_changes(&mut self) -> Vec<(NodeId, bool)> {
        let mut changes = std::mem::take(&mut self.details_changes);
        changes.retain(|(details, _)| self.is_live(*details));
        changes
    }

    fn own_root(&self, id: NodeId) -> NodeId {
        std::iter::successors(Some(id), |&at| self.node(at).parent)
            .last()
            .unwrap_or(id)
    }

    fn other_open_details(&self, details: NodeId) -> Vec<NodeId> {
        let name = self.attribute_key(details, &ns!(), &LocalName::from("name"));
        let root = self.own_root(details);
        name.map_or_else(Vec::new, |name| {
            self.open_details(name)
                .filter(|&other| other != details && self.is_under(root, other))
                .collect()
        })
    }

    fn close_details(&mut self, details: NodeId) {
        let open = QualName::new(None, ns!(), LocalName::from("open"));
        self.remove_attribute_keys(details, &open);
    }

    pub(super) fn details_attribute_changed(
        &mut self,
        details: NodeId,
        local: &str,
        was_there: bool,
        is_there: bool,
    ) {
        if !matches!(local, "open" | "name") || self.html_name(details) != Some("details") {
            return;
        }
        if local == "open" {
            if was_there == is_there {
                return;
            }
            self.details_changes.push((details, is_there));
            if is_there {
                for other in self.other_open_details(details) {
                    self.close_details(other);
                }
            }
        } else if self
            .attribute_key(details, &ns!(), &LocalName::from("open"))
            .is_some()
            && !self.other_open_details(details).is_empty()
        {
            self.close_details(details);
        }
    }

    pub(super) fn settle_details(&mut self, inserted: &[NodeId]) {
        let Some(&first) = inserted.first() else {
            return;
        };
        let mut surplus = Vec::new();
        for group in self.shared_details_names() {
            let (inside, outside): (Vec<_>, Vec<_>) = group
                .into_iter()
                .partition(|id| inserted.iter().any(|root| self.is_under(*root, *id)));
            if inside.is_empty() {
                continue;
            }
            let root = self.own_root(first);
            let mut is_taken = outside.iter().any(|&id| self.is_under(root, id));
            let all = inserted.iter().flat_map(|root| self.below(*root));
            for id in all.filter(|id| inside.contains(id)) {
                if is_taken {
                    surplus.push(id);
                }
                is_taken = true;
            }
        }
        if surplus.len() > 1 {
            let all = inserted.iter().flat_map(|root| self.below(*root));
            surplus = all.filter(|id| surplus.contains(id)).collect();
        }
        for details in surplus {
            self.close_details(details);
        }
    }
}

#[cfg(test)]
mod tests {
    use layout_dom_api::LayoutDomMut;

    use super::*;

    fn attr(name: &str) -> QualName {
        QualName::new(None, ns!(), LocalName::from(name))
    }

    fn details(dom: &mut ScriptedDom, name: &str, is_open: bool) -> NodeId {
        let node = dom.create_element(QualName::new(None, ns!(html), LocalName::from("details")));
        dom.set_attribute(node, attr("name"), name);
        if is_open {
            dom.set_attribute(node, attr("open"), "");
        }
        node
    }

    fn open(dom: &ScriptedDom, nodes: &[NodeId]) -> Vec<bool> {
        let open = LocalName::from("open");
        let is_open = |id: &NodeId| dom.attribute(*id, &ns!(), &open).is_some();
        nodes.iter().map(is_open).collect()
    }

    #[test]
    fn opening_one_closes_the_other_of_its_name() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let (first, second, other) = (
            details(&mut dom, "a", true),
            details(&mut dom, "a", false),
            details(&mut dom, "b", true),
        );
        for node in [first, second, other] {
            dom.append_child(root, node);
        }
        dom.take_details_changes();
        dom.set_attribute(second, attr("open"), "");
        dom.set_attribute(second, attr("open"), "again");
        assert_eq!(open(&dom, &[first, second, other]), [false, true, true]);
        assert_eq!(dom.take_details_changes(), [(second, true), (first, false)]);
        dom.set_attribute(other, attr("name"), "a");
        assert_eq!(open(&dom, &[first, second, other]), [false, true, false]);
        assert_eq!(dom.take_details_changes(), [(other, false)]);
        dom.set_attribute(second, attr("name"), "c");
        dom.set_attribute(other, attr("open"), "");
        assert_eq!(open(&dom, &[first, second, other]), [false, true, true]);
        assert!(dom.has_details_changes());
    }

    #[test]
    fn an_inserted_one_gives_way_to_the_one_that_is_open() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let (there, late) = (details(&mut dom, "a", true), details(&mut dom, "a", true));
        dom.append_child(root, there);
        assert_eq!(open(&dom, &[there, late]), [true, true]);
        dom.insert_before(root, late, Some(there));
        assert_eq!(open(&dom, &[there, late]), [true, false]);
        assert_eq!(
            dom.take_details_changes(),
            [(there, true), (late, true), (late, false)]
        );
    }

    #[test]
    fn of_several_parsed_together_the_first_stays_open() {
        let markup = "<details name=a open></details><details open name=a></details>\
                      <details name=b open></details><details name=b open></details>";
        let dom = ScriptedDom::from_document_source(
            &format!("<!doctype html><body>{markup}"),
            crate::document_format::DocumentFormat::default(),
        );
        let mut parsed = ScriptedDom::new();
        let root = parsed.document();
        let body = parsed.create_element(QualName::new(None, ns!(html), LocalName::from("body")));
        parsed.append_child(root, body);
        parsed.set_inner_html(body, markup);
        for dom in [&dom, &parsed] {
            let all: Vec<_> = dom
                .below(dom.document())
                .filter(|id| dom.html_name(*id) == Some("details"))
                .collect();
            assert_eq!(open(dom, &all), [true, false, true, false]);
        }
        parsed.take_details_changes();
        parsed.set_text_content(body, "");
        parsed.collect([]);
        assert!(!parsed.has_details_changes());
    }
}
