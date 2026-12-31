use super::*;
use genet_scripted_dom::activation::Effect;
use layout_dom_api::{LayoutDom, LocalName, Namespace};

pub(crate) fn link_policy(dom: &ScriptedDom, link: NodeId) -> &'static str {
    let attribute = |name: &str| dom.attribute(link, &Namespace::from(""), &LocalName::from(name));
    genet_host_api::referrer_policy::of_link(attribute("rel"), attribute("referrerpolicy"))
}

impl<'cx, E: ScriptEngine + 'cx> ScriptInvoker<'_, 'cx, E> {
    pub(super) fn begin_click(&mut self, target: TargetKey) -> bool {
        let TargetKey::Node(id) = target else {
            return false;
        };
        let Some((_, owner)) = current_host(self.cx).and_then(|host| owner_host(&host, id)) else {
            return false;
        };
        self.activation = owner.borrow_mut().dom.begin_activation(id);
        self.activation.is_some()
    }

    pub(super) fn finish_click(
        &mut self,
        origin: TargetKey,
        selected: Option<TargetKey>,
        canceled: bool,
        host_link: bool,
    ) -> Result<String, E::Error> {
        let (TargetKey::Node(origin), Some(TargetKey::Node(id)), Some(token)) =
            (origin, selected, self.activation.take())
        else {
            return Ok(String::new());
        };
        let Some((from, owner)) = current_host(self.cx).and_then(|host| owner_host(&host, id))
        else {
            return Ok(String::new());
        };
        let effect = owner
            .borrow_mut()
            .dom
            .finish_activation(id, origin, token, canceled);
        let (op, node) = match effect {
            Effect::None => return Ok(String::new()),
            Effect::InputChange => ('i', id),
            Effect::Submit => ('s', id),
            Effect::Reset => ('r', id),
            Effect::Use => ('b', id),
            Effect::Forward(node) => ('l', node),
            Effect::Toggle(node) => ('o', node),
            Effect::Navigate(url, name) => {
                if host_link {
                    crate::frames::hand_link_to_host(&owner.borrow(), from, id);
                    return Ok(format!("@{url}"));
                }
                let policy = link_policy(&owner.borrow().dom, id);
                let name = name.unwrap_or_else(|| {
                    crate::form_submission::fallback_target(&owner.borrow().dom)
                });
                let features = {
                    let owner = owner.borrow();
                    let rel = owner.dom.attribute(id, &Namespace::from(""), &LocalName::from("rel"));
                    crate::frames::windows::Features::link(&name, rel)
                };
                crate::frames::follow_link::<E>(self.cx, from, &name, &url, policy, &features)?;
                return Ok(String::new());
            },
        };
        Ok(format!("{op}n{},n{}", node.raw(), origin.raw()))
    }
}
