use genet_scripted_dom::{ElementRegistry, MarkupOptions};

use super::custom_elements::upgradable;
use super::*;

pub(super) fn code(registry: ElementRegistry) -> String {
    match registry {
        ElementRegistry::Global => String::new(),
        ElementRegistry::Null => "n".to_owned(),
        ElementRegistry::KeptNull => "k".to_owned(),
        ElementRegistry::Scoped(id) => id.to_string(),
    }
}

pub(super) fn decode(code: &str) -> ElementRegistry {
    match code {
        "n" => ElementRegistry::Null,
        "k" => ElementRegistry::KeptNull,
        code => code
            .parse()
            .map_or(ElementRegistry::Global, ElementRegistry::Scoped),
    }
}

fn text<E: ScriptEngine>(cx: &mut E::CallCx<'_>, index: usize) -> Result<String, E::Error> {
    let value = cx.arg(index);
    cx.value_to_string(&value)
}

pub(super) struct CopyRule {
    from_inert: bool,
    to_inert: bool,
    fallback: Option<ElementRegistry>,
}

impl CopyRule {
    pub(super) fn read<E: ScriptEngine>(
        cx: &mut E::CallCx<'_>,
        index: usize,
    ) -> Result<Self, E::Error> {
        let rule = text::<E>(cx, index)?;
        let (sides, fallback) = match rule.split_once('=') {
            Some((sides, fallback)) => (sides, Some(decode(fallback))),
            None => (rule.as_str(), None),
        };
        Ok(Self {
            from_inert: sides.starts_with('1'),
            to_inert: sides.ends_with('1'),
            fallback,
        })
    }

    pub(super) fn apply(&self, registry: ElementRegistry) -> ElementRegistry {
        registry.copied(self.from_inert, self.to_inert, self.fallback)
    }
}

pub(super) fn markup_options<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    index: usize,
) -> Result<MarkupOptions, E::Error> {
    let view = text::<E>(cx, index)?;
    let inert = view.strip_prefix('!');
    Ok(MarkupOptions {
        document_registry: inert.map(decode).unwrap_or_default(),
        is_inert: inert.is_some(),
        ..MarkupOptions::default()
    })
}

pub(crate) struct Registry;
impl<E: ScriptEngine> NativeFn<E> for Registry {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let registry = match cx.owned_node(&node)? {
            Some(node) => node.with_dom(|dom| dom.registry(node.id())),
            None => ElementRegistry::Null,
        };
        cx.make_string(&code(registry))
    }
}

pub(crate) struct SetRegistry;
impl<E: ScriptEngine> NativeFn<E> for SetRegistry {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let registry = decode(&text::<E>(cx, 1)?);
        if let Some(node) = cx.owned_node(&node)? {
            node.with_dom(|dom| dom.set_registry(node.id(), registry));
        }
        Ok(cx.undefined())
    }
}

pub(crate) struct CopyShadow;
impl<E: ScriptEngine> NativeFn<E> for CopyShadow {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (source, copy) = (cx.arg(0), cx.arg(1));
        let rule = CopyRule::read::<E>(cx, 2)?;
        if let (Some(source), Some(copy)) = (cx.owned_node(&source)?, cx.owned_node(&copy)?) {
            let (registry, is_declarative) = source.with_dom(|dom| {
                let root = source.id();
                (dom.registry(root), dom.shadow_is_declarative(root))
            });
            copy.with_dom(|dom| {
                dom.set_registry(copy.id(), rule.apply(registry));
                dom.set_shadow_declarative(copy.id(), is_declarative);
            });
        }
        Ok(cx.undefined())
    }
}

pub(crate) struct SettleAdopted;
impl<E: ScriptEngine> NativeFn<E> for SettleAdopted {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let root = cx.arg(0);
        let was_inert = text::<E>(cx, 1)? == "1";
        if let Some(root) = cx.owned_node(&root)? {
            root.with_dom(|dom| dom.settle_adopted_registries(root.id(), was_inert));
        }
        Ok(cx.undefined())
    }
}

pub(crate) struct Initialize;
impl<E: ScriptEngine> NativeFn<E> for Initialize {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let root = cx.arg(0);
        let registry = decode(&text::<E>(cx, 1)?);
        let is_inert = text::<E>(cx, 2)? == "1";
        let document = cx.arg(3);
        let (Some(root), Some(document)) = (cx.owned_node(&root)?, cx.owned_node(&document)?)
        else {
            return cx.make_string("");
        };
        let lines = root.with_dom(|dom| {
            let (found, has_changed) = dom.initialize_registry(root.id(), registry, is_inert);
            if has_changed {
                dom.use_registry(document.id(), registry);
            }
            let lines = found.into_iter().map(|id| upgradable(id, dom));
            lines.collect::<Vec<_>>().join("\n")
        });
        cx.make_string(&lines)
    }
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<Registry>("__ceRegistry", 1)?;
    engine.set_function::<SetRegistry>("__ceSetRegistry", 2)?;
    engine.set_function::<CopyShadow>("__ceCopyShadow", 3)?;
    engine.set_function::<SettleAdopted>("__ceSettleAdopted", 2)?;
    engine.set_function::<Initialize>("__ceInitialize", 4)?;
    Ok(())
}
