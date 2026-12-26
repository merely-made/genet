use genet_host_api::Asker;
use genet_scripted_dom::NodeId;

use super::*;

impl LiveryDocumentSession {
    pub(super) fn page(&self) -> PageContext {
        let dom = self.doc.dom();
        let mut metas = Vec::new();
        let mut open = vec![dom.document()];
        while let Some(node) = open.pop() {
            let is_referrer = self
                .attribute(node, "name")
                .is_some_and(|name| name.eq_ignore_ascii_case("referrer"));
            let is_meta = is_referrer
                && dom
                    .element_name(node)
                    .is_some_and(|name| name.local.as_str() == "meta");
            metas.extend(self.attribute(node, "content").filter(|_| is_meta));
            let children: Vec<_> = dom.dom_children(node).collect();
            open.extend(children.into_iter().rev());
        }
        PageContext::visited(self.address.clone())
            .with_referrer_policy(referrer_policy::of_document(&self.policy_headers, metas))
    }

    pub(super) fn asker_of_link(&self, inside: NodeId) -> Option<Asker> {
        let link = self.ancestor_matching(inside, |node, tag| {
            tag.eq_ignore_ascii_case("a") && self.attribute(node, "href").is_some()
        })?;
        let said = |name: &str| self.attribute(link, name);
        Some(Asker::link(
            &self.page(),
            said("rel"),
            said("referrerpolicy"),
        ))
    }
}
