// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::{ScriptEngine, read, runtime};

/// The JS to DOM to JS boundary must preserve even a single half of a pair.
pub(super) fn character_data_units_and_ranges<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.eval(
        r#"
        var high = '\uD83D', low = '\uDE80', pair = '🚀';
        var host = document.getElementById('host');
        var node = document.createTextNode(pair + '!');
        host.replaceChildren(node);
        var observer = new MutationObserver(function() {});
        observer.observe(node, {characterDataOldValue:true});
        var range = document.createRange();
        range.setStart(node, 1); range.setEnd(node, 2);
        node.insertData(1, 'x');
        var afterSplit = node.data === high + 'x' + low + '!' &&
            range.startOffset === 1 && range.endOffset === 3 &&
            range.toString() === 'x' + low;
        var cloned = node.cloneNode().data === node.data;
        node.deleteData(1, 1);
        var afterJoin = node.data === pair + '!' && range.startOffset === 1 &&
            range.endOffset === 2 && range.toString() === low;
        var records = observer.takeRecords();
        var oldUnits = records.length === 2 && records[0].oldValue === pair + '!' &&
            records[1].oldValue === high + 'x' + low + '!';
        var doc = document.implementation.createDocument(null, 'r', null);
        var text = doc.createTextNode(high), cdata = doc.createCDATASection(low);
        doc.documentElement.append(text, cdata);
        var aggregate = doc.documentElement.textContent === pair && text.data === high &&
            cdata.data === low && doc.importNode(cdata, true).data === low;
        var other = document.createComment(high + '\\uD83D\n\t' + low);
        var pi = document.createProcessingInstruction('test', low);
        var constructors = other.cloneNode().data === other.data && pi.data === low;
        var markup = document.createElement('i');
        markup.append(document.createTextNode('\uFFFD&' + high), other, pi);
        var fragment = '\uFFFD&amp;' + high + '<!--' + other.data + '--><?test ' + low + '>';
        var html = markup.innerHTML === fragment && markup.getHTML() === fragment &&
            markup.outerHTML === '<i>' + fragment + '</i>';
    "#,
    )
    .expect("round trip character data");
    assert_eq!(
        read(
            &mut rt,
            "[afterSplit, cloned, afterJoin, oldUnits, aggregate, constructors, html].join(',')"
        ),
        "true,true,true,true,true,true,true"
    );
}

pub(super) fn script_fragment_code_units<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    let result = read(
        &mut rt,
        r#"
        (function() { try {
        var host = document.getElementById('host');
        var hi = '\uD83D', lo = '\uDE80', replacement = '\uFFFD', mark = '\uE000';
        var literals = '\uE000\uE001\uE002\uE100\uE8FF';
        function check(ok, name) { if (!ok) throw new Error(name); }
        check(hi + lo === '🚀', 'supplier short string concatenation');
        var markup = [hi, replacement, mark].map(function(s) {
          return '<x' + s + ' a' + s + '="' + s + '" id="' + s + '">' + s + '</x' + s + '>';
        }).join('');
        host.innerHTML = markup;
        check(host.innerHTML === markup, 'serialized exact names, text and attribute values');
        [hi,replacement,mark].forEach(function(s,i) {
          var n = host.children[i];
          check(n.localName === 'x' + s && n.nodeName === 'X' + s, 'element name '+i);
          check(n.getAttributeNames()[0] === 'a' + s, 'attribute names '+i);
          check(n.attributes[0].nodeName === 'a' + s && n.attributes[0].value === s, 'Attr '+i);
          check(n.getAttribute('a'+s) === s && n.textContent === s, 'values '+i);
          check(document.getElementById(s) === n, 'ID '+i);
          check(host.getElementsByTagName('x'+s)[0] === n, 'tag lookup '+i);
        });
        check(host.querySelector('x'+hi) === host.children[1], 'CSS tag preprocessing');
        check(host.querySelector('[a'+hi+']') === host.children[1], 'CSS attribute preprocessing');
        check(host.querySelector('x'+mark) === host.children[2], 'CSS private use literal');
        check(host.querySelectorAll(':first-of-type').length === 3, 'CSS compares exact sibling names');
        check(!host.children[0].isEqualNode(host.children[1]) && host.children[0].isEqualNode(host.children[0].cloneNode(true)), 'DOM node comparison');
        check(!host.children[0].matches('[id*="'+mark+'"]'), 'CSS substring does not see encoding');
        var n = host.firstChild, a = n.attributes[0];
        var obs = new MutationObserver(function(){});
        obs.observe(n, {attributes:true,attributeOldValue:true});
        a.value = lo;
        var r = obs.takeRecords()[0];
        check(r.attributeName === 'a'+hi && r.oldValue === hi && a.value === lo, 'attribute mutation');
        var c = n.cloneNode(true);
        check(c.localName === n.localName && c.outerHTML === n.outerHTML, 'clone');
        var created = document.createElement('x'+hi);
        check(created.localName === 'x'+hi, 'createElement');
        var ns = 'urn:'+lo, pref = 'p'+hi, local = 'x'+lo;
        var namespaced = document.createElementNS(ns,pref+':'+local);
        check(namespaced.namespaceURI===ns && namespaced.prefix===pref && namespaced.localName===local,
            'namespace and prefix creation');
        namespaced.setAttributeNS(ns,pref+':'+local,hi);
        check(namespaced.getAttributeNS(ns,local)===hi && namespaced.attributes[0].name===pref+':'+local,
            'namespace and prefix lookup');
        var named = document.createAttribute('a'+hi);
        named.value = literals + lo;
        created.setAttributeNode(named);
        check(created.getAttribute('a'+hi) === literals+lo, 'createAttr');
        created.removeAttribute('a'+hi);
        check(!named.ownerElement && named.value === literals+lo, 'detached Attr');
        n.outerHTML = '<b title="'+literals+'&#xE000;&#057344;">'+hi+'&#xD800;</b>';
        check(host.firstChild.title === literals+mark+mark && host.firstChild.textContent === hi+replacement, 'outerHTML numeric references');
        host.innerHTML = '<script>&#xE000;'+hi+'</script><!--&#57344;'+lo+'--><p>&#xE000Z</p>';
        check(host.firstChild.textContent === '&#xE000;'+hi && host.childNodes[1].data === '&#57344;'+lo && host.lastChild.textContent === mark+'Z','raw and cooked references');
        var textarea = document.createElement('textarea');
        textarea.innerHTML = '&#xE000;<b>'+hi;
        check(textarea.firstChild.data === mark+'<b>'+hi,'RCDATA context');
        var template = document.createElement('template');
        template.innerHTML = '<b>'+lo+'</b>';
        check(template.content.firstChild.textContent === lo && template.innerHTML === '<b>'+lo+'</b>', 'template');
        var xml = document.implementation.createDocument('urn:x','r',null);
        xml.documentElement.innerHTML = '<Child>'+literals+'</Child>';
        var saved = xml.documentElement.firstChild;
        var error = '';
        try { xml.documentElement.innerHTML = '<Child>'+hi+'</Child>'; } catch(e) { error=e.name; }
        check(error==='SyntaxError' && xml.documentElement.firstChild===saved && saved.localName==='Child' && saved.textContent===literals, 'XML failure atomicity');
        return 'pass'; } catch(e) { return e.name + ': ' + e.message; } })()
    "#,
    );
    assert_eq!(result, "pass");
}
