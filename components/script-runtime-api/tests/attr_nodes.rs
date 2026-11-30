// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};

fn run<E: ScriptEngine>(runtime: &mut Runtime<E>, source: &str) {
    if let Err(error) = runtime.eval(source) {
        panic!("{}", runtime.describe_error(&error));
    }
}

fn attribute_lifecycle<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime
        .set_base_url("https://parent.test/index.html")
        .unwrap();
    runtime.parse_document_interleaved(
        "<body><div id=host data-label=parsed><span></span></div></body>",
        &NoScriptLoader,
    );
    run(
        &mut runtime,
        r#"
        function check(value, message) { if (!value) throw Error(message); }
        function throws(name, callback) {
            try { callback(); } catch (error) { check(error.name === name, error.name); return; }
            throw Error('Expected ' + name);
        }
        const host = document.getElementById('host');
        const map = host.attributes;
        const old = map['data-label'];
        check(old instanceof Node && old instanceof Attr && old.nodeType === 2, 'native Attr type');
        check(old === host.getAttributeNode('DATA-LABEL') && old === host.getAttributeNodeNS(null, 'data-label') &&
            old === map.item(1), 'parsed Attr has one identity');
        check(old.ownerElement === host && old.ownerDocument === document && old.baseURI === document.baseURI &&
            old.getRootNode() === old && old.parentNode === null && old.previousSibling === null &&
            old.firstChild === null && old.childNodes.length === 0 && !old.isConnected && !host.contains(old),
            'owner link does not imply tree parentage');
        check(map.id.compareDocumentPosition(old) === 36 && old.compareDocumentPosition(map.id) === 34 &&
            host.compareDocumentPosition(old) === 20 && old.compareDocumentPosition(host) === 10 &&
            old.compareDocumentPosition(host.firstChild) === 4, 'attribute document order');
        throws('HierarchyRequestError', () => host.appendChild(old));

        const range = document.createRange();
        range.setEnd(old, 0);
        range.selectNodeContents(old);
        check(range.startContainer === old && range.endContainer === old && range.collapsed &&
            range.commonAncestorContainer === old && range.toString() === '' && range.cloneContents().childNodes.length === 0,
            'attribute has a zero-length live range');
        throws('IndexSizeError', () => range.setStart(old, 1));
        throws('InvalidNodeTypeError', () => new StaticRange({startContainer: old, endContainer: old,
            startOffset: 0, endOffset: 0}));
        throws('TypeError', () => new StaticRange({startContainer: old, endContainer: host, startOffset: 0}));
        throws('TypeError', () => new StaticRange({startContainer: host, endContainer: host,
            startOffset: undefined, endOffset: 0}));
        const order = [];
        const offset = (name) => ({valueOf() { order.push(name + ' conversion'); return 0; }});
        const staticRange = new StaticRange({
            get startContainer() { order.push('startContainer'); return host; },
            get startOffset() { order.push('startOffset'); return offset('startOffset'); },
            get endContainer() { order.push('endContainer'); return host; },
            get endOffset() { order.push('endOffset'); return offset('endOffset'); },
        });
        check(staticRange.collapsed && staticRange.startOffset === 0 && staticRange.endOffset === 0 &&
            order.join(',') === 'endContainer,endOffset,endOffset conversion,startContainer,startOffset,startOffset conversion',
            'StaticRange converts dictionary members in order and keeps explicit zero');

        const observer = new MutationObserver(() => {});
        observer.observe(host, {attributes: true, attributeOldValue: true});
        old.value = 'first';
        old.nodeValue = null;
        host.setAttribute('data-label', 'kept');
        check(map['data-label'] === old && old.textContent === 'kept', 'updates keep the same Attr');
        const replacement = document.createAttribute('data-label');
        replacement.textContent = 'second';
        check(map.setNamedItem(replacement) === old && map.item(1) === replacement && old.ownerElement === null &&
            old.value === 'kept', 'replacement keeps order and detaches the old value');
        check(map.setNamedItemNS(replacement) === replacement && map.item(1) === replacement,
            'setting the same Attr is a no-op');
        check(map.removeNamedItem('data-label') === replacement && replacement.ownerElement === null &&
            replacement.value === 'second' && host.getAttributeNode('data-label') === null,
            'removal detaches the supplied identity');
        const changes = observer.takeRecords();
        check(changes.length === 5 && changes.every(record => record.type === 'attributes' &&
            record.target === host && record.attributeName === 'data-label') &&
            changes.map(record => record.oldValue).join(',') === 'parsed,first,,kept,second',
            'attached Attr writes use ordinary mutation records');
        old.textContent = 'detached';
        check(range.startContainer === old && range.endContainer === old && !observer.takeRecords().length,
            'a detached Attr remains a range boundary without mutating its former element');

        const xml = document.implementation.createDocument(null, 'root', null);
        const namespaced = document.createAttributeNS('urn:test', 'p:data');
        namespaced.value = 'copy';
        const copy = xml.importNode(namespaced, true);
        check(copy !== namespaced && copy.isEqualNode(namespaced) && copy.ownerElement === null &&
            copy.ownerDocument === xml && copy.namespaceURI === 'urn:test' && copy.name === 'p:data',
            'import preserves the Attr kind, name, and value');
        const root = xml.documentElement;
        check(root.setAttributeNodeNS(copy) === null && root.getAttributeNodeNS('urn:test', 'data') === copy,
            'reattach imported Attr');
        root.setAttributeNS('urn:test', 'q:data', 'updated');
        check(copy.value === 'updated' && copy.prefix === 'p', 'value update preserves original prefix');
        const clone = root.cloneNode(false).getAttributeNodeNS('urn:test', 'data');
        check(clone !== copy && clone.isEqualNode(copy) && clone.ownerDocument === xml,
            'element clone creates a distinct Attr');
        const differentPrefix = xml.createAttributeNS('urn:test', 'q:data');
        differentPrefix.value = 'other';
        check(root.setAttributeNodeNS(differentPrefix) === copy && differentPrefix.prefix === 'q' &&
            root.attributes.item(0) === differentPrefix && copy.prefix === 'p' && copy.value === 'updated',
            'replacement keeps each Attr’s own qualified name');
        check(xml.adoptNode(old) === old && old.ownerDocument === xml && range.startContainer === old,
            'same-arena adoption preserves detached Attr and range identity');

        root.setAttribute('data\u001fkey', 'allowed');
        check(root.attributes['data\u001fkey'] === root.getAttributeNode('data\u001fkey') &&
            root.attributes['data\u001fkey'].value === 'allowed', 'attribute records preserve literal characters');
        throws('NamespaceError', () => xml.createAttributeNS('', 'p:data'));
        throws('InvalidCharacterError', () => host.toggleAttribute('', false));

        const parsed = new DOMParser().parseFromString(
            '<root xmlns="urn:root" xmlns:p="urn:attrs" p:key="value"/>', 'application/xml');
        const parsedRoot = parsed.documentElement;
        const xmlns = 'http://www.w3.org/2000/xmlns/';
        const declaration = parsedRoot.getAttributeNodeNS(xmlns, 'p');
        const key = parsedRoot.getAttributeNodeNS('urn:attrs', 'key');
        check(declaration.value === 'urn:attrs' && parsedRoot.getAttributeNodeNS(xmlns, 'xmlns').value === 'urn:root',
            'parsed namespace declarations remain available through the DOM');
        const axis = parsed.evaluate('attribute::node()', parsedRoot, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE);
        const resolver = (prefix) => ({p: 'urn:attrs', decl: xmlns})[prefix] || null;
        check(axis.snapshotLength === 1 && axis.snapshotItem(0) === key,
            'XPath attribute::node() exposes only the ordinary Attr');
        check(parsed.evaluate('count(@*)', parsedRoot, null, XPathResult.NUMBER_TYPE).numberValue === 1,
            'XPath @* exposes only the ordinary Attr');
        check(parsed.evaluate('count(@decl:p)', parsedRoot, resolver, XPathResult.NUMBER_TYPE).numberValue === 0,
            'XPath qualified attribute lookup omits namespace declarations');
        check(parsed.evaluate('@p:key', parsedRoot, resolver, XPathResult.FIRST_ORDERED_NODE_TYPE).singleNodeValue === key,
            'XPath qualified attribute lookup preserves the ordinary Attr identity');
        check(parsed.evaluate('count(self::*)', key, null, XPathResult.NUMBER_TYPE).numberValue === 0,
            'XPath self::* still requires an Element');
        check(parsed.evaluate('..', declaration, null, XPathResult.FIRST_ORDERED_NODE_TYPE).singleNodeValue === parsedRoot,
            'a caller-supplied declaration retains its owner as an XPath context node');

        const guarded = document.createElement('div');
        guarded.setAttributeNS('urn:unrelated', 'q:other', 'untouched');
        const unrelated = guarded.getAttributeNodeNS('urn:unrelated', 'other');
        const shadowed = document.createAttributeNS('urn:original', 'p:original');
        shadowed.value = 'a';
        Object.defineProperties(shadowed, {
            name: {get() { throw Error('attribute methods must use the native name'); }},
            namespaceURI: {value: 'urn:unrelated'}, localName: {value: 'other'}, prefix: {value: 'q'},
        });
        const deliveredAttrChanges = [];
        const guardedObserver = new MutationObserver(records => deliveredAttrChanges.push(...records));
        guardedObserver.observe(guarded, {attributes: true, attributeOldValue: true});
        check(guarded.setAttributeNode(shadowed) === null && shadowed.ownerElement === guarded,
            'attachment ignores shadowed name getters');
        throws('TypeError', () => Element.prototype.removeAttributeNode.call(document, shadowed));
        shadowed.value = 'b';
        const cleanClone = shadowed.cloneNode();
        check(cleanClone.namespaceURI === 'urn:original' && cleanClone.name === 'p:original' &&
            cleanClone.value === 'b' && shadowed.isEqualNode(cleanClone) &&
            unrelated.compareDocumentPosition(shadowed) === 36 &&
            document.evaluate('..', shadowed, null, XPathResult.FIRST_ORDERED_NODE_TYPE).singleNodeValue === guarded,
            'shadowing cannot change native Attr identity, namespace, or order');
        check(guarded.removeAttributeNode(shadowed) === shadowed && shadowed.ownerElement === null &&
            shadowed.value === 'b' && guarded.getAttributeNodeNS('urn:original', 'original') === null &&
            guarded.getAttributeNodeNS('urn:unrelated', 'other') === unrelated && unrelated.value === 'untouched',
            'removal detaches only the supplied Attr');

        const reactions = [];
        customElements.define('attr-reaction-probe', class extends HTMLElement {
            static get observedAttributes() { return ['data-reactive']; }
            attributeChangedCallback(name, previous, value) { reactions.push([name, previous, value]); }
        });
        const custom = document.createElement('attr-reaction-probe');
        const reactive = document.createAttribute('data-reactive');
        reactive.value = 'first';
        custom.attributes.setNamedItemNS(reactive);
        reactive.value = 'second';
        custom.attributes.removeNamedItemNS(null, 'data-reactive');
        check(JSON.stringify(reactions) === JSON.stringify([
            ['data-reactive', null, 'first'], ['data-reactive', 'first', 'second'], ['data-reactive', 'second', null]
        ]), 'attribute mutation uses custom-element reactions');
    "#,
    );
    runtime.run_microtasks();
    run(
        &mut runtime,
        r#"
        check(deliveredAttrChanges.length === 3 && deliveredAttrChanges.every(record =>
            record.target === guarded && record.attributeName === 'original' && record.attributeNamespace === 'urn:original') &&
            deliveredAttrChanges.map(record => record.oldValue).join(',') === ',a,b',
            'attachment, write, and removal each deliver the correct observer record');
    "#,
    );
}

fn cross_arena_attributes<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime
        .set_base_url("https://parent.test/index.html")
        .unwrap();
    runtime.parse_document_interleaved("<body><iframe id=frame></iframe></body>", &NoScriptLoader);
    runtime.run_event_loop(20).unwrap();
    run(
        &mut runtime,
        r#"
        function check(value, message) { if (!value) throw Error(message); }
        const child = document.getElementById('frame').contentWindow;
        const target = child.document;
        const source = document.createElement('div');
        source.setAttributeNS('urn:test', 'p:attr', 'source');
        const attr = source.getAttributeNodeNS('urn:test', 'attr');
        const prototype = Object.getPrototypeOf(attr);
        const destination = target.createElement('div');
        target.body.appendChild(destination);
        let attrEvents = 0, ownerEvents = 0;
        attr.addEventListener('attr-identity-probe', (event) => {
            check(event.target === attr, 'event target remains the original Attr');
            attrEvents++;
        });
        destination.addEventListener('attr-identity-probe', () => ownerEvents++);
        let wrongOwner;
        try { destination.setAttributeNode(attr); } catch (error) { wrongOwner = error.name; }
        check(wrongOwner === 'InUseAttributeError' && attr.ownerElement === source,
            'in-use cross-arena attach is atomic');
        const range = document.createRange();
        range.setStart(attr, 0);
        check(target.adoptNode(attr) === attr && attr.ownerElement === null && attr.ownerDocument === target &&
            !source.hasAttributeNS('urn:test', 'attr') && attr.value === 'source' &&
            Object.getPrototypeOf(attr) === prototype && range.startContainer === attr,
            'cross-arena direct adoption detaches the original Attr');
        check(destination.setAttributeNodeNS(attr) === null && destination.attributes.item(0) === attr,
            'attach to the destination without changing identity');
        attr.dispatchEvent(new Event('attr-identity-probe', {bubbles: true}));
        const copied = document.importNode(attr);
        check(copied.ownerDocument === document && copied.ownerElement === null && copied.isEqualNode(attr),
            'cross-arena import clones without detaching');
        check(document.adoptNode(destination) === destination && destination.attributes.item(0) === attr &&
            attr.ownerElement === destination && attr.ownerDocument === document && attr.prefix === 'p' &&
            range.startContainer === attr, 'element transfer carries its Attr identity and range');
        attr.dispatchEvent(new Event('attr-identity-probe', {bubbles: true}));
        check(attrEvents === 2 && ownerEvents === 0, 'adoption retains Attr listeners without bubbling to its owner');
        destination.removeAttributeNS('urn:test', 'attr');
        check(attr.ownerElement === null && attr.ownerDocument === document && attr.value === 'source',
            'normal removal retains the latest adopting document');
        const foreign = target.createAttribute('new');
        foreign.value = 'moved implicitly';
        let wrongReceiver;
        try { Element.prototype.setAttributeNode.call(document, foreign); } catch (error) { wrongReceiver = error.name; }
        check(wrongReceiver === 'TypeError' && foreign.ownerDocument === target && foreign.ownerElement === null &&
            foreign.value === 'moved implicitly', 'wrong Element receiver cannot move a foreign Attr');
        check(destination.setAttributeNode(foreign) === null && foreign.ownerDocument === document &&
            foreign.ownerElement === destination && destination.getAttribute('new') === 'moved implicitly',
            'implicit cross-arena attach moves a detached Attr');

        const retainedAttr = (() => {
            const owner = target.createElement('div');
            const detached = document.createAttribute('data-retained');
            owner.retainedExpando = 'owner identity';
            owner.setAttributeNode(detached);
            return detached;
        })();
        const retainedOwner = (() => {
            const owner = document.createElement('div');
            const detached = target.createAttribute('data-retained');
            detached.retainedExpando = 'attribute identity';
            owner.setAttributeNode(detached);
            return owner;
        })();
    "#,
    );
    runtime.collect_garbage();
    run(
        &mut runtime,
        r#"
        check(retainedAttr.ownerElement.retainedExpando === 'owner identity',
            'an attached Attr is the sole anchor of its detached owner across realms');
        check(retainedOwner.getAttributeNode('data-retained').retainedExpando === 'attribute identity',
            'the detached owner keeps its cross-realm Attr identity');
    "#,
    );
}

#[test]
fn attribute_lifecycle_boa() {
    attribute_lifecycle::<script_engine_boa::BoaEngine>();
}

#[test]
fn attribute_lifecycle_nova() {
    attribute_lifecycle::<script_engine_nova::NovaEngine>();
}

#[test]
fn cross_arena_attributes_boa() {
    cross_arena_attributes::<script_engine_boa::BoaEngine>();
}

#[test]
fn cross_arena_attributes_nova() {
    cross_arena_attributes::<script_engine_nova::NovaEngine>();
}
