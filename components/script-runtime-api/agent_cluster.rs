use std::cell::RefCell;

use browsing_context_api::Origin;
use script_engine_api::{CallCx, NativeFn, RealmId, ScriptEngine};

use crate::indexeddb::site;
use crate::{HostState, SharedHost};

pub(crate) struct AgentCluster;

impl<E: ScriptEngine> NativeFn<E> for AgentCluster {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let cluster = current::<E>(cx);
        cx.make_string(&cluster)
    }
}

pub(crate) fn current<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> String {
    let realm = cx.current_realm();
    let data = cx.host_data();
    let host = data.and_then(|data| data.downcast::<RefCell<HostState>>().ok());
    host.map_or_else(String::new, |host| cluster_of(&host, realm))
}

fn cluster_of(host: &SharedHost, realm: RealmId) -> String {
    let state = host.borrow();
    if let Some(cluster) = &state.agent_cluster {
        return cluster.clone();
    }
    let url = state.base_url.as_deref().unwrap_or("about:blank");
    let mut nonce = 0;
    let origin = state.agent.upgrade().and_then(|agent| {
        let mut agent = agent.borrow_mut();
        nonce = agent.partition_nonce.number();
        agent.frames.document_origin(realm, url)
    });
    match origin.unwrap_or_else(|| Origin::of_url(url, 0)) {
        Origin::Opaque(serial) => format!("opaque:{nonce}.{serial}"),
        origin => site(&origin.serialize()),
    }
}
