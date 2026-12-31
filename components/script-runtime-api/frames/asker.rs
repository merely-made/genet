use genet_host_api::Asker;

use super::*;
use crate::policy::{document_policy, parse_attribute};
use crate::{AgentState, FetchRequest};

pub(super) enum NavigationSource {
    Document,
    Form(NodeId),
    FrameSource,
    Revisit(Asker),
}

impl NavigationSource {
    pub(super) fn form(&self) -> Option<NodeId> {
        match self {
            Self::Form(form) => Some(*form),
            _ => None,
        }
    }
}

pub(crate) fn name_asker(host: &HostState, realm: RealmId, request: &mut FetchRequest) {
    let policy = document_policy(host);
    (request.origin, request.referrer) = crate::request_client::asker(host, realm);
    request.referrer_policy =
        parse_attribute(&request.referrer_policy).map_or(policy.referrer_policy, str::to_owned);
    request.upgrade_insecure_requests = policy.upgrade_insecure_requests;
    request.block_all_mixed_content = policy.block_all_mixed_content;
}

pub(super) fn sign(
    agent: &AgentState,
    from: RealmId,
    target: RealmId,
    source: &NavigationSource,
    request: &mut FetchRequest,
) {
    let is_top = agent.frames.top_realm() == target || agent.frames.opened(target);
    request.destination = if is_top {
        Destination::Document
    } else {
        Destination::Iframe
    };
    let Some(host) = agent.hosts.get(&from) else {
        return;
    };
    let host = host.borrow();
    if matches!(source, NavigationSource::FrameSource) {
        let record = agent.frames.records.get(&target);
        let policy = record.and_then(|it| iframe_attribute(&host, it.owner, "referrerpolicy"));
        request.referrer_policy = policy.unwrap_or_default().to_owned();
    }
    name_asker(&host, from, request);
    if is_top && source.form().is_none() && !shares_host(host.asks_as(), &request.url) {
        request.upgrade_insecure_requests = false;
    }
    if let NavigationSource::Revisit(first) = source {
        request.origin.clone_from(&first.origin);
        request.referrer.clone_from(&first.referrer);
        request.referrer_policy.clone_from(&first.referrer_policy);
    }
}

fn shares_host(page: Option<&str>, url: &str) -> bool {
    let host = |url: &str| url::Url::parse(url).ok()?.host_str().map(str::to_owned);
    page.and_then(host)
        .is_some_and(|page| host(url).as_ref() == Some(&page))
}

pub(crate) fn reload<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    realm: RealmId,
    url: &str,
) -> Result<E::Value, E::Error> {
    let Some(agent) = host::<E>(cx).and_then(|host| host.borrow().agent.upgrade()) else {
        return Ok(cx.undefined());
    };
    let source = NavigationSource::Revisit(agent.borrow().first_asker(realm));
    queue_navigation::<E>(cx, realm, realm, navigation_get(url), true, source, None)
}

pub(super) fn is_web(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|url| crate::request_client::is_http(&url))
}

impl AgentState {
    pub(super) fn is_open_above(&self, realm: RealmId, url: &str) -> bool {
        let mut above = Some(realm).filter(|_| !url.starts_with("about:"));
        while let Some(realm) = above {
            let shown = self.hosts.get(&realm).map(|host| host.borrow());
            let shown = shown.as_ref().and_then(|host| host.base_url.as_deref());
            if shown.is_some_and(|shown| without_fragment(shown) == without_fragment(url)) {
                return true;
            }
            above = self.frames.records.get(&realm).map(|record| record.parent);
        }
        false
    }

    fn first_asker(&self, realm: RealmId) -> Asker {
        let context = self.frames.context_of(realm);
        let tree = self.frames.tree.as_ref();
        match context.and_then(|context| tree?.get(context)) {
            Some(context) => context.document().asker.clone(),
            None => self.frames.top_asker.clone(),
        }
    }
}

impl<E: ScriptEngine> crate::Runtime<E> {
    pub fn set_asker(&mut self, asker: Asker) {
        let mut host = self.host.borrow_mut();
        let url = host.base_url.as_deref().unwrap_or_default();
        host.document_referrer = asker.document_referrer(url);
        drop(host);
        self.agent.borrow_mut().frames.top_asker = asker;
    }

    pub fn take_link_asker(&mut self) -> Option<Asker> {
        self.agent.borrow_mut().frames.link_asker.take()
    }

    pub fn asker_of_link_around(&self, node: NodeId) -> Option<Asker> {
        let host = self.host.borrow();
        let mut around = Some(node);
        while let Some(node) = around {
            let is_link = host
                .dom
                .element_name(node)
                .is_some_and(|name| matches!(name.local.as_str(), "a" | "area"));
            if is_link && iframe_attribute(&host, node, "href").is_some() {
                return Some(asker_of_link(&host, self.top_realm(), node));
            }
            around = host.dom.parent(node);
        }
        None
    }
}

pub(crate) fn follow_link<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    from: RealmId,
    name: &str,
    url: &str,
    referrer_policy: &str,
    features: &windows::Features,
) -> Result<E::Value, E::Error> {
    let mut request = FetchRequest {
        referrer_policy: referrer_policy.to_owned(),
        ..navigation_get(url)
    };
    let Some(target) = windows::choose::<E>(cx, from, name, &mut request, features)? else {
        return Ok(cx.undefined());
    };
    navigate_request::<E>(cx, from, target, request, false)
}

fn asker_of_link(host: &HostState, realm: RealmId, link: NodeId) -> Asker {
    let mut request = navigation_get("");
    request.referrer_policy = crate::events::link_policy(&host.dom, link).to_owned();
    request.user_activation = true;
    name_asker(host, realm, &mut request);
    Asker::of(&request)
}

pub(crate) fn hand_link_to_host(host: &HostState, realm: RealmId, link: NodeId) {
    if let Some(agent) = host.agent.upgrade() {
        agent.borrow_mut().frames.link_asker = Some(asker_of_link(host, realm, link));
    }
}
