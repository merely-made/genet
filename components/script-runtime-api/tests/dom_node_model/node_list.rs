// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::{ScriptEngine, console};

fn snapshot_and_length_lookup<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            r#"
            const host = document.body;
            host.append(document.createElement('span'), document.createElement('span'));
            const live = host.childNodes;
            const list = host.querySelectorAll('span');
            const last = list[1];
            host.removeChild(last);
            console.log([live === host.childNodes, live.length, list.length,
              list[1] === last, list.item(1) === last, Array.from(list).length,
              list instanceof NodeList].join(','));
            console.log([Reflect.deleteProperty(list, '1'), Reflect.set(list, '1', null),
              Reflect.defineProperty(list, '2', {value: 0}), Reflect.preventExtensions(list)].join(','));
            const length = Object.getOwnPropertyDescriptor(NodeList.prototype, 'length').get;
            function readLength(receiver) {
              try { return length.call(receiver); } catch (error) { return error.name; }
            }
            console.log([readLength(list), readLength(live), readLength({}),
              readLength(Object.create(list)), readLength(new Proxy(list, {})),
              typeof globalThis.__domMakeNodeListLengthGetter].join(','));
            Object.prototype.get = () => null;
            try {
              if (list[1] !== last) throw new Error('snapshot inherited a proxy trap');
            } finally {
              delete Object.prototype.get;
            }
            const hasOwn = Object.hasOwn;
            try {
              Object.hasOwn = () => false;
              if (Reflect.deleteProperty(list, '1') || list.item(1) !== last)
                throw new Error('author code changed a snapshot index');
            } finally {
              Object.hasOwn = hasOwn;
            }
            const second = host.querySelectorAll('*'), third = host.querySelectorAll('*');
            Object.defineProperty(list, 'length', {get() { return 1; }});
            Object.setPrototypeOf(second, {get length() { return 0; }});
            Object.defineProperty(NodeList.prototype, 'length', {get() { return 9; }});
            console.log([list.length, second.length, third.length, list.item(1) === last,
              Array.prototype.indexOf.call(list, last)].join(','));
        "#
        ),
        [
            "true,1,2,true,true,2,true",
            "false,false,false,false",
            "2,1,TypeError,TypeError,TypeError,undefined",
            "1,0,9,true,-1"
        ]
    );
}

per_backend!(
    snapshot_and_length_lookup,
    node_list_snapshot_on_boa,
    node_list_snapshot_on_nova
);
