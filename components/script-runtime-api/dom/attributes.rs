// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Native handoff and mutation of Attr identities.

use super::*;

/// Enumerate names as DOMStrings without sending them through a scalar JSON reader.
pub(crate) struct AttributeRecords<const COUNT_ONLY: bool>;
impl<E: ScriptEngine, const COUNT_ONLY: bool> NativeFn<E> for AttributeRecords<COUNT_ONLY> {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        let Some(id) = cx.owned_node(&el)? else {
            return cx.make_string("");
        };
        if COUNT_ONLY {
            let any = id.with_dom(|dom| dom.attribute_keys(id.id()).next().is_some());
            return cx.make_string(if any { "1" } else { "" });
        }
        let names = id.with_dom(|dom| dom.attribute_name_keys(id.id()));
        let append = cx.arg(1);
        let this = cx.undefined();
        for (ns, prefix, local) in names {
            let ns = cx.key_to_value(&ns)?;
            let prefix = cx.key_to_value(&prefix)?;
            let local = cx.key_to_value(&local)?;
            E::call_from_call(cx, &append, &this, &[ns, prefix, local])?;
        }
        Ok(cx.undefined())
    }
}

/// Resolve an attribute's identity, allocating it on the first explicit lookup.
pub(crate) struct AttributeNode;
impl<E: ScriptEngine> NativeFn<E> for AttributeNode {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let element = cx.arg(0);
        let Some(owner) = cx.owned_node(&element)? else {
            return Ok(cx.make_null());
        };
        let ns = cx.arg(1);
        let local = cx.arg(2);
        let ns = Namespace::from(cx.key_from_value(&ns)?.as_str());
        let local = LocalName::from(cx.key_from_value(&local)?.as_str());
        match owner.with_dom(|dom| dom.attribute_node_by_keys(owner.id(), &ns, &local)) {
            Some(attr) => reflect_pinned::<E>(cx, attr.raw()),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct MaterializedAttributes;
impl<E: ScriptEngine> NativeFn<E> for MaterializedAttributes {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let element = cx.arg(0);
        let Some(owner) = cx.owned_node(&element)? else {
            return Ok(cx.undefined());
        };
        let append = cx.arg(1);
        let ids = owner.with_dom(|dom| dom.materialized_attributes(owner.id()).collect::<Vec<_>>());
        let this = cx.undefined();
        for id in ids {
            let attr = reflect_pinned::<E>(cx, id.raw())?;
            E::call_from_call(cx, &append, &this, &[attr])?;
        }
        Ok(cx.undefined())
    }
}

pub(crate) struct CreateAttribute;
impl<E: ScriptEngine> NativeFn<E> for CreateAttribute {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let document = cx.arg(0);
        let Some(owner) = cx.owned_node(&document)? else {
            return Ok(cx.make_null());
        };
        let ns = cx.arg(1);
        let prefix = cx.arg(2);
        let local = cx.arg(3);
        let value = cx.arg(4);
        let ns = Namespace::from(cx.key_from_value(&ns)?.as_str());
        let prefix = cx.key_from_value(&prefix)?;
        let prefix = (!prefix.is_empty()).then(|| Prefix::from(prefix.as_str()));
        let local = LocalName::from(cx.key_from_value(&local)?.as_str());
        let value = cx.key_from_value(&value)?;
        let id = owner
            .with_dom(|dom| dom.create_attribute_keys(QualName::new(prefix, ns, local), &value));
        reflect_pinned::<E>(cx, id.raw())
    }
}

pub(crate) struct AttributeOwner;
impl<E: ScriptEngine> NativeFn<E> for AttributeOwner {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let attribute = cx.arg(0);
        let Some(attr) = cx.owned_node(&attribute)? else {
            return Ok(cx.make_null());
        };
        match attr.with_dom(|dom| dom.attribute_owner(attr.id())) {
            Some(owner) => reflect_pinned::<E>(cx, owner.raw()),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct SetAttributeNode;
impl<E: ScriptEngine> NativeFn<E> for SetAttributeNode {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let element = cx.arg(0);
        let attribute = cx.arg(1);
        let (Some(element), Some(attr)) = (cx.owned_node(&element)?, cx.owned_node(&attribute)?)
        else {
            return Ok(cx.make_null());
        };
        super::adoption::require_same_owner(cx, &[&element, &attr])?;
        let old = element.with_dom(|dom| dom.set_attribute_node(element.id(), attr.id()));
        super::root_connected_subtree::<E>(cx, attr.id());
        match old {
            Some(old) => reflect_pinned::<E>(cx, old.raw()),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct SetAttributeNodeValue;
impl<E: ScriptEngine> NativeFn<E> for SetAttributeNodeValue {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let attribute = cx.arg(0);
        let value = cx.arg(1);
        let Some(attr) = cx.owned_node(&attribute)? else {
            return Ok(cx.undefined());
        };
        let value = cx.key_from_value(&value)?;
        attr.with_dom(|dom| {
            if dom.kind(attr.id()) == NodeKind::Attribute {
                dom.set_attribute_node_key(attr.id(), &value);
            }
        });
        Ok(cx.undefined())
    }
}
