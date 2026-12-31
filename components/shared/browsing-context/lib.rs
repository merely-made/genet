use std::collections::HashMap;

use genet_host_api::Asker;

mod opener;
mod windows;

pub use opener::{GroupSwitch, OpenerPolicies, OpenerPolicy};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct BrowsingContextId {
    index: u32,
    generation: u32,
}

impl BrowsingContextId {
    pub fn slot(self) -> u32 {
        self.index
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Origin {
    Tuple {
        scheme: String,
        host: String,
        port: Option<u16>,
    },
    Opaque(u64),
}

impl Origin {
    pub fn of_url(url: &str, opaque_serial: u64) -> Self {
        match url::Url::parse(url).map(|url| url.origin()) {
            Ok(url::Origin::Tuple(scheme, host, port)) => Origin::Tuple {
                port: (Some(port) != default_port(&scheme)).then_some(port),
                scheme,
                host: host.to_string(),
            },
            Ok(url::Origin::Opaque(_)) | Err(_) => Origin::Opaque(opaque_serial),
        }
    }

    pub fn is_same_origin(&self, other: &Self) -> bool {
        self == other
    }

    pub fn serialize(&self) -> String {
        match self {
            Origin::Opaque(_) => "null".to_owned(),
            Origin::Tuple { scheme, host, port } => match port {
                Some(port) => format!("{scheme}://{host}:{port}"),
                None => format!("{scheme}://{host}"),
            },
        }
    }

    pub fn is_opaque(&self) -> bool {
        matches!(self, Origin::Opaque(_))
    }
}

fn default_port(scheme: &str) -> Option<u16> {
    match scheme {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        "ftp" => Some(21),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SandboxFlags(u32);

impl SandboxFlags {
    pub const NAVIGATION: Self = Self(1 << 0);
    pub const PLUGINS: Self = Self(1 << 1);
    pub const ORIGIN: Self = Self(1 << 2);
    pub const FORMS: Self = Self(1 << 3);
    pub const POINTER_LOCK: Self = Self(1 << 4);
    pub const SCRIPTS: Self = Self(1 << 5);
    pub const AUTOMATIC_FEATURES: Self = Self(1 << 6);
    pub const TOP_NAVIGATION: Self = Self(1 << 7);
    pub const MODALS: Self = Self(1 << 8);
    pub const ORIENTATION_LOCK: Self = Self(1 << 9);
    pub const PRESENTATION: Self = Self(1 << 10);
    pub const DOWNLOADS: Self = Self(1 << 11);
    pub const TOP_NAVIGATION_BY_USER_ACTIVATION: Self = Self(1 << 12);
    pub const TOP_NAVIGATION_TO_CUSTOM_PROTOCOLS: Self = Self(1 << 13);

    pub const POPUPS: Self = Self(1 << 14);
    pub const PROPAGATE: Self = Self(1 << 15);

    pub const NONE: Self = Self(0);

    pub const FULL: Self = Self(
        Self::NAVIGATION.0
            | Self::PLUGINS.0
            | Self::ORIGIN.0
            | Self::FORMS.0
            | Self::POINTER_LOCK.0
            | Self::SCRIPTS.0
            | Self::AUTOMATIC_FEATURES.0
            | Self::TOP_NAVIGATION.0
            | Self::MODALS.0
            | Self::ORIENTATION_LOCK.0
            | Self::PRESENTATION.0
            | Self::DOWNLOADS.0
            | Self::TOP_NAVIGATION_BY_USER_ACTIVATION.0
            | Self::TOP_NAVIGATION_TO_CUSTOM_PROTOCOLS.0
            | Self::POPUPS.0
            | Self::PROPAGATE.0,
    );

    pub fn contains(self, flag: Self) -> bool {
        self.0 & flag.0 == flag.0 && flag.0 != 0
    }

    pub fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn parse(attribute: Option<&str>) -> Self {
        let Some(attribute) = attribute else {
            return Self::NONE;
        };
        let mut flags = Self::FULL;
        for token in attribute.split_ascii_whitespace() {
            let unset = match token.to_ascii_lowercase().as_str() {
                "allow-navigation" => Self::NAVIGATION,
                "allow-plugins" => Self::PLUGINS,
                "allow-same-origin" => Self::ORIGIN,
                "allow-forms" => Self::FORMS,
                "allow-pointer-lock" => Self::POINTER_LOCK,
                "allow-scripts" => Self::SCRIPTS,
                "allow-popups" => Self::POPUPS.union(Self::TOP_NAVIGATION_TO_CUSTOM_PROTOCOLS),
                "allow-popups-to-escape-sandbox" => Self::PROPAGATE,
                "allow-top-navigation" => Self::TOP_NAVIGATION
                    .union(Self::TOP_NAVIGATION_BY_USER_ACTIVATION)
                    .union(Self::TOP_NAVIGATION_TO_CUSTOM_PROTOCOLS),
                "allow-top-navigation-by-user-activation" => {
                    Self::TOP_NAVIGATION_BY_USER_ACTIVATION
                },
                "allow-top-navigation-to-custom-protocols" => {
                    Self::TOP_NAVIGATION_TO_CUSTOM_PROTOCOLS
                },
                "allow-modals" => Self::MODALS,
                "allow-orientation-lock" => Self::ORIENTATION_LOCK,
                "allow-presentation" => Self::PRESENTATION,
                "allow-downloads" => Self::DOWNLOADS,
                _ => Self::NONE,
            };
            flags = Self(flags.0 & !unset.0);
        }
        flags
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FrameLoading {
    #[default]
    Eager,
    Lazy,
}

impl FrameLoading {
    pub fn parse(attribute: Option<&str>) -> Self {
        match attribute {
            Some(value) if value.trim().eq_ignore_ascii_case("lazy") => FrameLoading::Lazy,
            _ => FrameLoading::Eager,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoryEntry {
    pub url: String,
    pub state: Option<String>,
    pub title: Option<String>,
    pub document: u64,
    pub asker: Asker,
}

impl HistoryEntry {
    pub fn for_url(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            state: None,
            title: None,
            document: 0,
            asker: Asker::default(),
        }
    }

    #[must_use]
    pub fn in_document(mut self, serial: u64) -> Self {
        self.document = serial;
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionHistory {
    entries: Vec<HistoryEntry>,
    current: usize,
    generation: u64,
}

impl SessionHistory {
    pub fn new(entry: HistoryEntry) -> Self {
        Self {
            entries: vec![entry],
            current: 0,
            generation: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    pub fn index(&self) -> usize {
        self.current
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn target(&self, delta: i64) -> Option<(usize, &HistoryEntry)> {
        let target = i64::try_from(self.current).ok()?.checked_add(delta)?;
        let target = usize::try_from(target).ok()?;
        self.entries.get(target).map(|entry| (target, entry))
    }

    pub fn select_if_unchanged(&mut self, target: usize, generation: u64) -> bool {
        if self.generation != generation || target >= self.entries.len() {
            return false;
        }
        self.current = target;
        self.generation = self.generation.wrapping_add(1);
        true
    }

    pub fn current(&self) -> &HistoryEntry {
        &self.entries[self.current]
    }

    pub fn current_mut(&mut self) -> &mut HistoryEntry {
        self.generation = self.generation.wrapping_add(1);
        &mut self.entries[self.current]
    }

    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    pub fn push(&mut self, entry: HistoryEntry) {
        self.entries.truncate(self.current + 1);
        self.entries.push(entry);
        self.current = self.entries.len() - 1;
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn replace(&mut self, entry: HistoryEntry) {
        self.entries[self.current] = entry;
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn go(&mut self, delta: i64) -> Option<&HistoryEntry> {
        let target = self.target(delta)?.0;
        self.current = target;
        self.generation = self.generation.wrapping_add(1);
        Some(&self.entries[target])
    }

    pub fn can_go(&self, delta: i64) -> bool {
        self.target(delta).is_some()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActiveDocument {
    pub url: String,
    pub origin: Origin,
    pub initial_about_blank: bool,
    pub asker: Asker,
}

impl ActiveDocument {
    pub fn initial_about_blank(origin: Origin) -> Self {
        Self {
            url: "about:blank".to_owned(),
            origin,
            initial_about_blank: true,
            asker: Asker::default(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct BrowsingContext {
    id: BrowsingContextId,
    parent: Option<BrowsingContextId>,
    children: Vec<BrowsingContextId>,
    container: Option<u64>,
    name: String,
    document: ActiveDocument,
    history: SessionHistory,
    sandbox: SandboxFlags,
    allow: String,
    loading: FrameLoading,
    document_serial: u64,
}

impl BrowsingContext {
    pub fn id(&self) -> BrowsingContextId {
        self.id
    }

    pub fn parent(&self) -> Option<BrowsingContextId> {
        self.parent
    }

    pub fn children(&self) -> &[BrowsingContextId] {
        &self.children
    }

    pub fn container(&self) -> Option<u64> {
        self.container
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
    }

    pub fn document(&self) -> &ActiveDocument {
        &self.document
    }

    pub fn history(&self) -> &SessionHistory {
        &self.history
    }

    pub fn history_mut(&mut self) -> &mut SessionHistory {
        &mut self.history
    }

    pub fn sandbox(&self) -> SandboxFlags {
        self.sandbox
    }

    pub fn allow(&self) -> &str {
        &self.allow
    }

    pub fn loading(&self) -> FrameLoading {
        self.loading
    }

    pub fn navigate(&mut self, document: ActiveDocument) {
        self.navigate_with(document, false);
    }

    pub fn document_serial(&self) -> u64 {
        self.document_serial
    }

    pub fn set_asker(&mut self, asker: Asker) {
        self.document.asker = asker;
    }

    fn leave_document(&mut self) {
        for entry in &mut self.history.entries {
            if entry.document == self.document_serial {
                entry.asker.clone_from(&self.document.asker);
            }
        }
        self.document_serial += 1;
    }

    pub fn navigate_with(&mut self, document: ActiveDocument, replace: bool) {
        self.leave_document();
        let entry = HistoryEntry::for_url(document.url.clone()).in_document(self.document_serial);
        if replace || self.document.initial_about_blank {
            self.history.replace(entry);
        } else {
            self.history.push(entry);
        }
        self.document = document;
    }

    pub fn activate_traversed_document(&mut self, document: ActiveDocument) {
        let old_serial = self.history.current().document;
        self.leave_document();
        for entry in &mut self.history.entries {
            if entry.document == old_serial {
                entry.document = self.document_serial;
            }
        }
        self.history.current_mut().url = document.url.clone();
        self.document = document;
    }

    pub fn set_document_url(&mut self, url: impl Into<String>) {
        let url = url.into();
        self.document.initial_about_blank = false;
        self.document.url = url;
    }
}

#[derive(Clone, Debug)]
pub struct BrowsingContextTree {
    slots: Vec<Slot>,
    free: Vec<u32>,
    top: BrowsingContextId,
    next_opaque: u64,
    opened: indexmap::IndexMap<BrowsingContextId, windows::Opened>,
    next_group: u64,
    host_group: u64,
}

#[derive(Clone, Debug)]
struct Slot {
    generation: u32,
    context: Option<BrowsingContext>,
}

impl BrowsingContextTree {
    pub fn new(url: impl Into<String>) -> Self {
        let url = url.into();
        let mut tree = Self {
            slots: Vec::new(),
            free: Vec::new(),
            top: BrowsingContextId {
                index: 0,
                generation: 0,
            },
            next_opaque: 0,
            opened: indexmap::IndexMap::new(),
            next_group: 1,
            host_group: 0,
        };
        let origin = tree.mint_origin(&url);
        let top = tree.insert(BrowsingContext {
            id: BrowsingContextId {
                index: 0,
                generation: 0,
            },
            parent: None,
            children: Vec::new(),
            container: None,
            name: String::new(),
            document: ActiveDocument {
                url: url.clone(),
                origin,
                initial_about_blank: false,
                asker: Asker::default(),
            },
            history: SessionHistory::new(HistoryEntry::for_url(url)),
            sandbox: SandboxFlags::NONE,
            allow: String::new(),
            loading: FrameLoading::Eager,
            document_serial: 0,
        });
        tree.top = top;
        tree
    }

    pub fn mint_origin(&mut self, url: &str) -> Origin {
        let serial = self.next_opaque;
        let origin = Origin::of_url(url, serial);
        if origin.is_opaque() {
            self.next_opaque += 1;
        }
        origin
    }

    pub fn mint_opaque_origin(&mut self) -> Origin {
        let origin = Origin::Opaque(self.next_opaque);
        self.next_opaque += 1;
        origin
    }

    pub fn top(&self) -> BrowsingContextId {
        self.top
    }

    pub fn get(&self, id: BrowsingContextId) -> Option<&BrowsingContext> {
        let slot = self.slots.get(usize::try_from(id.index).ok()?)?;
        (slot.generation == id.generation)
            .then_some(slot.context.as_ref())
            .flatten()
    }

    pub fn get_mut(&mut self, id: BrowsingContextId) -> Option<&mut BrowsingContext> {
        let slot = self.slots.get_mut(usize::try_from(id.index).ok()?)?;
        (slot.generation == id.generation)
            .then_some(slot.context.as_mut())
            .flatten()
    }

    pub fn iter(&self) -> impl Iterator<Item = &BrowsingContext> {
        self.slots.iter().filter_map(|slot| slot.context.as_ref())
    }

    pub fn len(&self) -> usize {
        self.slots
            .iter()
            .filter(|slot| slot.context.is_some())
            .count()
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    pub fn create_child(
        &mut self,
        parent: BrowsingContextId,
        container: u64,
        attributes: &FrameAttributes,
    ) -> Option<BrowsingContextId> {
        let parent_context = self.get(parent)?;
        let inherited_sandbox = parent_context.sandbox;
        let parent_origin = parent_context.document.origin.clone();
        let sandbox = inherited_sandbox.union(SandboxFlags::parse(attributes.sandbox.as_deref()));
        let origin = if sandbox.contains(SandboxFlags::ORIGIN) {
            self.mint_opaque_origin()
        } else {
            parent_origin
        };
        let id = self.insert(BrowsingContext {
            id: BrowsingContextId {
                index: 0,
                generation: 0,
            },
            parent: Some(parent),
            children: Vec::new(),
            container: Some(container),
            name: attributes.name.clone().unwrap_or_default(),
            document: ActiveDocument::initial_about_blank(origin),
            history: SessionHistory::new(HistoryEntry::for_url("about:blank")),
            sandbox,
            allow: attributes.allow.clone().unwrap_or_default(),
            loading: FrameLoading::parse(attributes.loading.as_deref()),
            document_serial: 0,
        });
        self.get_mut(parent)?.children.push(id);
        Some(id)
    }

    pub fn discard(&mut self, id: BrowsingContextId) -> Vec<BrowsingContextId> {
        let mut order = Vec::new();
        self.collect_descendants(id, &mut order);
        if let Some(parent) = self.get(id).and_then(|context| context.parent)
            && let Some(parent) = self.get_mut(parent)
        {
            parent.children.retain(|child| *child != id);
        }
        for discarded in &order {
            self.opened.shift_remove(discarded);
            let Ok(index) = usize::try_from(discarded.index) else {
                continue;
            };
            let slot = &mut self.slots[index];
            slot.context = None;
            slot.generation = slot.generation.wrapping_add(1);
            self.free.push(discarded.index);
        }
        order
    }

    fn collect_descendants(&self, id: BrowsingContextId, out: &mut Vec<BrowsingContextId>) {
        let Some(context) = self.get(id) else {
            return;
        };
        for child in context.children.clone() {
            self.collect_descendants(child, out);
        }
        out.push(id);
    }

    pub fn context_for_container(&self, container: u64) -> Option<BrowsingContextId> {
        self.iter()
            .find(|context| context.container == Some(container))
            .map(BrowsingContext::id)
    }

    pub fn parent_of(&self, id: BrowsingContextId) -> Option<BrowsingContextId> {
        Some(self.get(id)?.parent.unwrap_or(id))
    }

    pub fn top_of(&self, id: BrowsingContextId) -> Option<BrowsingContextId> {
        let mut current = self.get(id)?;
        while let Some(parent) = current.parent {
            current = self.get(parent)?;
        }
        Some(current.id)
    }

    pub fn frames_of(&self, id: BrowsingContextId) -> &[BrowsingContextId] {
        self.get(id).map_or(&[], BrowsingContext::children)
    }

    pub fn named_frame(&self, id: BrowsingContextId, name: &str) -> Option<BrowsingContextId> {
        self.frames_of(id)
            .iter()
            .copied()
            .find(|child| self.get(*child).is_some_and(|child| child.name == name))
    }

    pub fn is_same_origin(&self, a: BrowsingContextId, b: BrowsingContextId) -> bool {
        match (self.get(a), self.get(b)) {
            (Some(a), Some(b)) => a.document.origin.is_same_origin(&b.document.origin),
            _ => false,
        }
    }

    pub fn containers(&self) -> HashMap<u64, BrowsingContextId> {
        self.iter()
            .filter_map(|context| Some((context.container?, context.id)))
            .collect()
    }

    fn insert(&mut self, mut context: BrowsingContext) -> BrowsingContextId {
        let index = match self.free.pop() {
            Some(index) => index,
            None => {
                self.slots.push(Slot {
                    generation: 0,
                    context: None,
                });
                u32::try_from(self.slots.len() - 1).expect("browsing-context slot fits in u32")
            },
        };
        let slot = &mut self.slots[index as usize];
        let id = BrowsingContextId {
            index,
            generation: slot.generation,
        };
        context.id = id;
        slot.context = Some(context);
        id
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FrameAttributes {
    pub name: Option<String>,
    pub sandbox: Option<String>,
    pub allow: Option<String>,
    pub loading: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tuple_origin_drops_its_default_port_and_folds_its_host() {
        assert_eq!(
            Origin::of_url("HTTPS://Example.COM:443/a?b#c", 0).serialize(),
            "https://example.com"
        );
        assert_eq!(
            Origin::of_url("http://example.com:8080/", 0).serialize(),
            "http://example.com:8080"
        );
        assert_eq!(
            Origin::of_url("http://user:pw@example.com/", 0).serialize(),
            "http://example.com"
        );
        assert_eq!(
            Origin::of_url("https://[::1]:8443/", 0).serialize(),
            "https://[::1]:8443"
        );
    }

    #[test]
    fn a_tuple_origin_uses_the_url_parsers_host_normalization() {
        assert_eq!(
            Origin::of_url("https://BÜCHER.example/path", 0).serialize(),
            "https://xn--bcher-kva.example"
        );
        assert_eq!(
            Origin::of_url("http://127.1/path", 0).serialize(),
            "http://127.0.0.1"
        );
        assert_eq!(
            Origin::of_url(r"https:\\EXAMPLE.com\path", 0).serialize(),
            "https://example.com"
        );
    }

    #[test]
    fn invalid_authorities_get_distinct_opaque_origins() {
        for url in [
            "http://example.com:invalid/",
            "http://example.com:65536/",
            "http://[::1/",
        ] {
            let first = Origin::of_url(url, 1);
            let second = Origin::of_url(url, 2);
            assert_eq!(first, Origin::Opaque(1), "{url}");
            assert!(!first.is_same_origin(&second), "{url}");
        }
    }

    #[test]
    fn blob_urls_use_their_inner_url_origin_when_it_is_a_tuple() {
        let blob = Origin::of_url("blob:https://EXAMPLE.com:443/id", 0);
        let inner = Origin::of_url("https://example.com/path", 1);
        assert!(blob.is_same_origin(&inner));
        assert_eq!(blob.serialize(), "https://example.com");

        for url in ["blob:about:blank", "blob:file:///tmp/a", "blob:invalid"] {
            assert_eq!(Origin::of_url(url, 2), Origin::Opaque(2), "{url}");
        }
    }

    #[test]
    fn about_data_and_file_urls_have_opaque_origins_that_match_nothing() {
        for url in ["about:blank", "data:text/html,x", "file:///c/page.html"] {
            let first = Origin::of_url(url, 1);
            let second = Origin::of_url(url, 2);
            assert!(first.is_opaque(), "{url} should be opaque");
            assert_eq!(first.serialize(), "null");
            assert!(
                !first.is_same_origin(&second),
                "{url}: two opaque origins must not match"
            );
            assert!(first.is_same_origin(&first.clone()));
        }
    }

    #[test]
    fn an_absent_sandbox_sets_nothing_and_a_bare_one_sets_everything() {
        assert!(SandboxFlags::parse(None).is_empty());
        let bare = SandboxFlags::parse(Some(""));
        assert!(bare.contains(SandboxFlags::SCRIPTS));
        assert!(bare.contains(SandboxFlags::ORIGIN));
        assert!(bare.contains(SandboxFlags::FORMS));
    }

    #[test]
    fn a_sandbox_token_unsets_exactly_its_flag() {
        let flags = SandboxFlags::parse(Some("allow-scripts  ALLOW-Forms"));
        assert!(!flags.contains(SandboxFlags::SCRIPTS));
        assert!(!flags.contains(SandboxFlags::FORMS));
        assert!(flags.contains(SandboxFlags::ORIGIN));
        assert!(flags.contains(SandboxFlags::TOP_NAVIGATION));
        let unknown = SandboxFlags::parse(Some("allow-everything"));
        assert_eq!(unknown, SandboxFlags::FULL);
    }

    #[test]
    fn allow_top_navigation_also_unsets_its_two_narrower_flags() {
        let flags = SandboxFlags::parse(Some("allow-top-navigation"));
        assert!(!flags.contains(SandboxFlags::TOP_NAVIGATION));
        assert!(!flags.contains(SandboxFlags::TOP_NAVIGATION_BY_USER_ACTIVATION));
        assert!(!flags.contains(SandboxFlags::TOP_NAVIGATION_TO_CUSTOM_PROTOCOLS));
    }

    #[test]
    fn loading_is_eager_unless_the_value_is_exactly_lazy() {
        assert_eq!(FrameLoading::parse(None), FrameLoading::Eager);
        assert_eq!(FrameLoading::parse(Some(" LAZY ")), FrameLoading::Lazy);
        assert_eq!(FrameLoading::parse(Some("nonsense")), FrameLoading::Eager);
    }

    fn frame(sandbox: Option<&str>) -> FrameAttributes {
        FrameAttributes {
            sandbox: sandbox.map(str::to_owned),
            ..Default::default()
        }
    }

    #[test]
    fn a_child_starts_on_the_initial_about_blank_with_its_parents_origin() {
        let mut tree = BrowsingContextTree::new("https://example.com/parent.html");
        let child = tree
            .create_child(tree.top(), 7, &frame(None))
            .expect("child context");
        let child = tree.get(child).expect("live child");
        assert_eq!(child.document().url, "about:blank");
        assert!(child.document().initial_about_blank);
        assert_eq!(child.document().origin.serialize(), "https://example.com");
        assert_eq!(child.history().len(), 1);
    }

    #[test]
    fn a_sandbox_without_allow_same_origin_gives_the_child_an_opaque_origin() {
        let mut tree = BrowsingContextTree::new("https://example.com/parent.html");
        let sandboxed = tree
            .create_child(tree.top(), 1, &frame(Some("allow-scripts")))
            .expect("child");
        let same = tree
            .create_child(tree.top(), 2, &frame(Some("allow-same-origin")))
            .expect("child");
        assert!(tree.get(sandboxed).unwrap().document().origin.is_opaque());
        assert!(!tree.is_same_origin(tree.top(), sandboxed));
        assert!(tree.is_same_origin(tree.top(), same));
    }

    #[test]
    fn sandbox_flags_are_inherited_and_a_child_cannot_take_them_back() {
        let mut tree = BrowsingContextTree::new("https://example.com/");
        let outer = tree
            .create_child(tree.top(), 1, &frame(Some("allow-same-origin")))
            .expect("outer");
        let inner = tree
            .create_child(outer, 2, &frame(Some("allow-scripts allow-same-origin")))
            .expect("inner");
        assert!(
            tree.get(inner)
                .unwrap()
                .sandbox()
                .contains(SandboxFlags::SCRIPTS)
        );
        assert!(
            !tree
                .get(outer)
                .unwrap()
                .sandbox()
                .contains(SandboxFlags::ORIGIN)
        );
    }

    #[test]
    fn the_first_load_replaces_the_initial_about_blank_entry_and_the_next_pushes() {
        let mut tree = BrowsingContextTree::new("https://example.com/");
        let child = tree
            .create_child(tree.top(), 1, &frame(None))
            .expect("child");
        let origin = tree.mint_origin("https://example.com/a.html");
        let context = tree.get_mut(child).expect("child");
        context.navigate(ActiveDocument {
            url: "https://example.com/a.html".into(),
            origin: origin.clone(),
            initial_about_blank: false,
            asker: Asker::default(),
        });
        assert_eq!(context.history().len(), 1);
        assert_eq!(
            context.history().current().url,
            "https://example.com/a.html"
        );
        context.navigate(ActiveDocument {
            url: "https://example.com/b.html".into(),
            origin,
            initial_about_blank: false,
            asker: Asker::default(),
        });
        assert_eq!(context.history().len(), 2);
        assert_eq!(context.history().index(), 1);
    }

    #[test]
    fn an_entry_remembers_who_asked_for_its_document() {
        let mut tree = BrowsingContextTree::new("https://example.com/a");
        let top = tree.top();
        let asker = |origin: &str| Asker {
            origin: origin.into(),
            ..Asker::default()
        };
        let page = |url: &str, from: &str| ActiveDocument {
            url: url.into(),
            origin: Origin::of_url(url, 0),
            initial_about_blank: false,
            asker: asker(from),
        };
        let context = tree.get_mut(top).unwrap();
        context.set_asker(asker("first"));
        let pushed = HistoryEntry::for_url("https://example.com/a?2");
        context.history_mut().push(pushed.in_document(0));
        context.navigate_with(page("https://example.com/b", "second"), false);
        let askers = |context: &BrowsingContext| -> Vec<String> {
            let entries = context.history().entries().iter();
            entries.map(|entry| entry.asker.origin.clone()).collect()
        };
        assert_eq!(askers(context), ["first", "first", ""]);
        context.history_mut().go(-1);
        context.activate_traversed_document(page("https://example.com/a?2", "first"));
        assert_eq!(askers(context), ["first", "first", "second"]);
        assert_eq!(context.document().asker.origin, "first");
    }

    #[test]
    fn push_state_discards_the_forward_list_and_go_refuses_to_leave_the_range() {
        let mut history = SessionHistory::new(HistoryEntry::for_url("https://example.com/a"));
        history.push(HistoryEntry::for_url("https://example.com/b"));
        history.push(HistoryEntry::for_url("https://example.com/c"));
        assert_eq!(history.len(), 3);
        assert_eq!(
            history.go(-2).map(|entry| entry.url.as_str()),
            Some("https://example.com/a")
        );
        assert!(history.go(-1).is_none());
        assert_eq!(history.index(), 0);
        assert!(history.can_go(2));
        history.push(HistoryEntry {
            state: Some("{\"n\":1}".into()),
            ..HistoryEntry::for_url("https://example.com/a")
        });
        assert_eq!(history.len(), 2);
        assert_eq!(history.index(), 1);
        assert_eq!(history.current().state.as_deref(), Some("{\"n\":1}"));
        history.replace(HistoryEntry {
            state: Some("{\"n\":2}".into()),
            ..HistoryEntry::for_url("https://example.com/a")
        });
        assert_eq!(history.len(), 2);
        assert_eq!(history.current().state.as_deref(), Some("{\"n\":2}"));
    }

    #[test]
    fn parent_top_and_frames_read_the_tree() {
        let mut tree = BrowsingContextTree::new("https://example.com/");
        let top = tree.top();
        let a = tree
            .create_child(
                top,
                1,
                &FrameAttributes {
                    name: Some("alpha".into()),
                    ..Default::default()
                },
            )
            .expect("a");
        let b = tree.create_child(top, 2, &frame(None)).expect("b");
        let nested = tree.create_child(a, 3, &frame(None)).expect("nested");

        assert_eq!(tree.frames_of(top), &[a, b]);
        assert_eq!(tree.frames_of(a), &[nested]);
        assert_eq!(tree.parent_of(nested), Some(a));
        assert_eq!(tree.parent_of(top), Some(top));
        assert_eq!(tree.top_of(nested), Some(top));
        assert_eq!(tree.named_frame(top, "alpha"), Some(a));
        assert_eq!(tree.named_frame(top, "missing"), None);
        assert_eq!(tree.context_for_container(3), Some(nested));
    }

    #[test]
    fn discarding_a_context_retires_its_descendants_child_first() {
        let mut tree = BrowsingContextTree::new("https://example.com/");
        let top = tree.top();
        let a = tree.create_child(top, 1, &frame(None)).expect("a");
        let nested = tree.create_child(a, 2, &frame(None)).expect("nested");
        let deep = tree.create_child(nested, 3, &frame(None)).expect("deep");

        let discarded = tree.discard(a);
        assert_eq!(discarded, vec![deep, nested, a]);
        assert!(tree.get(a).is_none());
        assert!(tree.get(nested).is_none());
        assert!(tree.frames_of(top).is_empty());
        assert_eq!(tree.len(), 1);

        let fresh = tree.create_child(top, 9, &frame(None)).expect("fresh");
        assert_ne!(fresh, a);
        assert!(tree.get(a).is_none());
        assert_eq!(tree.context_for_container(9), Some(fresh));
    }
}
