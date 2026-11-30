// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};

fn progress_event_getters<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://parent.test/").unwrap();
    rt.parse_document_interleaved("<body><iframe></iframe>", &NoScriptLoader);
    rt.run_event_loop(20).unwrap();
    let result = rt.eval(
        r#"
        const child = document.querySelector('iframe').contentWindow;
        const reads = [];
        const before = child.performance.now();
        const event = new child.ProgressEvent('progress', {
          get lengthComputable() { reads.push('lengthComputable'); return true; },
          get loaded() { reads.push('loaded'); return '2.5'; },
          get total() { reads.push('total'); return 5; }
        });
        const stamp = Object.getOwnPropertyDescriptor(Event.prototype, 'timeStamp').get.call(event);
        if (!(before <= stamp && stamp <= child.performance.now())) throw Error('creation timestamp');
        if (Reflect.set(event, 'timeStamp', -1) || Reflect.set(event, 'isTrusted', true) ||
            Reflect.deleteProperty(event, 'isTrusted')) throw Error('event state is writable');
        event.initEvent('load', false, false);
        document.body.dispatchEvent(event);
        if (event.isTrusted !== false || event.timeStamp !== stamp) throw Error('redispatched event state');
        if (reads.join(',') !== 'lengthComputable,loaded,total') throw Error('dictionary reads');
        for (const [key, value] of [['lengthComputable', true], ['loaded', 2.5], ['total', 5]]) {
          const getter = Object.getOwnPropertyDescriptor(ProgressEvent.prototype, key).get;
          if (Object.hasOwn(event, key) || Reflect.set(event, key, 99)) throw Error(key + ' is writable');
          Object.defineProperty(event, key, {value: 99});
          if (getter.call(event) !== value) throw Error(key + ' lost its cross-realm value');
          let rejected = false;
          try { getter.call(Object.create(event)); } catch (e) { rejected = e instanceof TypeError; }
          if (!rejected) throw Error(key + ' accepted a forged receiver');
        }
        "#,
    );
    if let Err(e) = result {
        panic!("{}", rt.describe_error(&e));
    }
}

#[test]
fn progress_event_getters_boa() {
    progress_event_getters::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn progress_event_getters_nova() {
    progress_event_getters::<script_engine_nova::NovaEngine>();
}
