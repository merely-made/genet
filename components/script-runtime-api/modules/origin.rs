use std::collections::HashMap;
use std::rc::Rc;

use script_engine_api::{RealmId, ScriptOrigin};
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum Credentials {
    Omit,
    #[default]
    SameOrigin,
    Include,
}

impl Credentials {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Omit => "omit",
            Self::SameOrigin => "same-origin",
            Self::Include => "include",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct FetchOptions {
    pub(crate) credentials: Credentials,
    pub(crate) referrer_policy: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Origin {
    pub(crate) realm: RealmId,
    pub(crate) base_url: Url,
    pub(crate) options: FetchOptions,
}

#[derive(Default)]
pub(crate) struct Origins {
    ids: HashMap<Rc<Origin>, ScriptOrigin>,
    known: HashMap<ScriptOrigin, Rc<Origin>>,
    last: ScriptOrigin,
}

impl Origins {
    pub(crate) fn intern(&mut self, origin: Rc<Origin>) -> ScriptOrigin {
        if let Some(&id) = self.ids.get(&origin) {
            return id;
        }
        self.last += 1;
        self.known.insert(self.last, origin.clone());
        self.ids.insert(origin, self.last);
        self.last
    }

    pub(crate) fn get(&self, id: ScriptOrigin) -> Option<Rc<Origin>> {
        self.known.get(&id).cloned()
    }

    pub(crate) fn remove_realm(&mut self, realm: RealmId) {
        self.ids.retain(|origin, _| origin.realm != realm);
        self.known.retain(|_, origin| origin.realm != realm);
    }
}
