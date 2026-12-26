use genet_page_storage::{Limits, PageStorage, WindowId};
use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};

const PAGE: &str = "https://site.test/dir/page?q#part";

fn open_in<E: ScriptEngine>(
    storage: &PageStorage,
    window: WindowId,
    url: &str,
    html: &str,
) -> Runtime<E> {
    let mut runtime = Runtime::<E>::new().unwrap();
    runtime.set_page_storage(storage.clone(), window);
    runtime.set_base_url(url).unwrap();
    runtime.parse_document_interleaved(html, &NoScriptLoader);
    runtime.run_timers(64, 0.0).unwrap();
    runtime
}

fn open<E: ScriptEngine>(storage: &PageStorage, url: &str) -> Runtime<E> {
    open_in(storage, WindowId::next(), url, "<body></body>")
}

fn says<E: ScriptEngine>(runtime: &mut Runtime<E>, script: &str) -> String {
    let told = format!("console.log(String((function() {{ {script} }})()));");
    runtime.eval(&told).unwrap();
    let host = runtime.host();
    let last = host.borrow_mut().console.pop();
    last.unwrap()
}

fn both_areas_are_maps<E: ScriptEngine>() {
    let mut page = open::<E>(&PageStorage::default(), PAGE);
    for name in ["localStorage", "sessionStorage"] {
        let script = r"
            var s = NAME, said = [];
            s.setItem('a', '1'); s.b = 2; s[3] = null;
            said.push(s.length, s.a, s.getItem('b'), s['3'], s.getItem('none'), s.none);
            said.push('a' in s, 'none' in s, Object.keys(s).join('+'), s.key(1), s.key(9));
            said.push(delete s.a, s.a, delete s.none, s.length, JSON.stringify(s));
            var seen = []; for (var key in s) seen.push(key);
            said.push(seen.join('+'));
            s.clear(); said.push(s.length, s === NAME, String(s), s instanceof Storage);
            return said.join('|');"
            .replace("NAME", name);
        let said = says(&mut page, &script);
        assert!(said.starts_with("3|1|2|null||"), "{name}: {said}");
        assert!(
            said.contains("|true|false|a+b+3|b||true||true|2|"),
            "{name}: {said}"
        );
        assert!(
            said.contains(r#"{"3":"null","b":"2"}"#) || said.contains(r#"{"b":"2","3":"null"}"#),
            "{name}: {said}"
        );
        assert!(
            said.ends_with("|0|true|[object Storage]|true"),
            "{name}: {said}"
        );
    }
    assert_eq!(
        says(
            &mut page,
            "localStorage.x = 1; return sessionStorage.length;"
        ),
        "0"
    );
}

fn what_the_interface_has_hides_items<E: ScriptEngine>() {
    let mut page = open::<E>(&PageStorage::default(), PAGE);
    let said = says(
        &mut page,
        r"var s = localStorage, said = [];
          s.length = 'long'; s.getItem = 'mine';
          said.push(s.length, typeof s.getItem, Storage.prototype.getItem.call(s, 'length'), s.getItem('getItem'));
          said.push(Object.keys(s).length, Object.getOwnPropertyDescriptor(s, 'length'));
          said.push(delete s.length, s.getItem('length'));
          var symbol = Symbol(); s[symbol] = 5; said.push(s[symbol], s.length, typeof s[symbol]);
          Object.defineProperty(s, 'x', { value: { toString: function() { return 'text'; } } });
          said.push(s.x, JSON.stringify(Object.getOwnPropertyDescriptor(s, 'x')));
          try { Object.defineProperty(s, 'y', { get: function() {} }); } catch (e) { said.push(e.name); }
          var heir = Object.create(s); heir.z = 1; said.push(s.getItem('z'), heir.z, heir.x);
          return said.join('|');",
    );
    assert_eq!(
        said,
        "2|function|long|mine|0||true|long|5|2|number|text|\
         {\"value\":\"text\",\"writable\":true,\"enumerable\":true,\"configurable\":true}|TypeError||1|text"
    );
}

fn wrong_calls_are_refused<E: ScriptEngine>() {
    let mut page = open::<E>(&PageStorage::default(), PAGE);
    for call in [
        "new Storage()",
        "Storage()",
        "localStorage.getItem()",
        "localStorage.setItem('a')",
        "localStorage.key()",
        "Storage.prototype.getItem.call({}, 'a')",
        "Storage.prototype.length",
        "Object.preventExtensions(localStorage)",
        "localStorage.setItem(Symbol(), 'a')",
    ] {
        let script = format!("try {{ {call}; }} catch (e) {{ return e.name; }}");
        assert_eq!(says(&mut page, &script), "TypeError", "{call}");
    }
}

fn a_full_area_throws<E: ScriptEngine>() {
    let storage = PageStorage::in_memory(Limits {
        local: 20,
        session: 4,
        ..Limits::default()
    });
    let mut page = open::<E>(&storage, PAGE);
    let said = says(
        &mut page,
        r"localStorage.a = '123';
          try { localStorage.a = 'x'.repeat(20); } catch (e) {
              return [e instanceof QuotaExceededError, e instanceof DOMException, e.name, e.code, e.quota,
                  e.requested, localStorage.a].join('|');
          }",
    );
    assert_eq!(said, "true|true|QuotaExceededError|22|||123");
    let said = says(
        &mut page,
        r"var e = structuredClone(new QuotaExceededError('m', { quota: 1, requested: 2.5 })), said = [];
          said.push(e instanceof QuotaExceededError, e.message, e.quota, e.requested);
          said.push(new DOMException('', 'QuotaExceededError') instanceof QuotaExceededError);
          [{ quota: -1 }, { quota: 3, requested: 2 }, { quota: NaN }, 5].forEach(function(given) {
              try { new QuotaExceededError('', given); } catch (e) { said.push(e.name); }
          });
          return said.join('|');",
    );
    assert_eq!(
        said,
        "true|m|1|2.5|false|RangeError|RangeError|TypeError|TypeError"
    );
}

fn a_page_without_an_origin_may_not_store<E: ScriptEngine>() {
    let storage = PageStorage::default();
    for url in ["data:text/html,x", "about:blank"] {
        let mut page = open::<E>(&storage, url);
        let script =
            "try { localStorage; } catch (e) { return e.name + ('localStorage' in window); }";
        assert_eq!(says(&mut page, script), "SecurityErrortrue", "{url}");
    }
    assert!(storage.held().unwrap().is_empty());
}

const LISTEN: &str = r"
    window.told = [];
    window.addEventListener('storage', function(e) {
        told.push([e.key, e.oldValue, e.newValue, e.url,
            e.storageArea === localStorage ? 'local' : e.storageArea === sessionStorage ? 'session' : '?',
            e.isTrusted, e.bubbles, e.constructor.name].join(','));
    });";

fn told<E: ScriptEngine>(runtime: &mut Runtime<E>) -> String {
    runtime.run_timers(64, 1.0).unwrap();
    says(runtime, "return told.splice(0).join(' ');")
}

fn pages_hear_of_each_other<E: ScriptEngine>() {
    let storage = PageStorage::default();
    let mut writer = open::<E>(&storage, PAGE);
    let mut other = open::<E>(&storage, "https://site.test/other");
    let mut stranger = open::<E>(&storage, "https://elsewhere.test/");
    for page in [&mut writer, &mut other, &mut stranger] {
        page.eval(LISTEN).unwrap();
    }
    writer
        .eval(
            "localStorage.a = 1; localStorage.a = 1; localStorage.a = 2; delete localStorage.a;
             localStorage.b = ''; localStorage.clear(); localStorage.clear(); sessionStorage.a = 1;",
        )
        .unwrap();
    let from = |rest: &str| format!("{rest},{PAGE},local,true,false,StorageEvent");
    let expected = [
        from("a,,1"),
        from("a,1,2"),
        from("a,2,"),
        from("b,,"),
        from(",,"),
    ]
    .join(" ");
    assert_eq!(told(&mut other), expected);
    assert_eq!(told(&mut writer), "");
    assert_eq!(told(&mut stranger), "");
    assert_eq!(
        says(
            &mut other,
            "return localStorage.length + sessionStorage.length;"
        ),
        "0"
    );
}

fn frames_of_a_window_share_its_session<E: ScriptEngine>() {
    let storage = PageStorage::default();
    let window = WindowId::next();
    let html = "<body><iframe></iframe><iframe sandbox=allow-scripts></iframe></body>";
    let mut page = open_in::<E>(&storage, window, PAGE, html);
    page.eval(LISTEN).unwrap();
    page.eval(
        "window.inside = [];
         frames[0].onstorage = function(e) { inside.push(e.key + (e.storageArea === frames[0].sessionStorage)); };
         sessionStorage.a = 1;",
    )
    .unwrap();
    page.run_timers(64, 1.0).unwrap();
    assert_eq!(
        says(
            &mut page,
            "return inside.join() + frames[0].sessionStorage.a;"
        ),
        "atrue1"
    );
    page.eval("frames[0].sessionStorage.a = 2;").unwrap();
    assert_eq!(
        told(&mut page),
        "a,1,2,about:blank,session,true,false,StorageEvent"
    );
    drop(page);
    let mut next = open_in::<E>(&storage, window, "https://site.test/next", "");
    assert_eq!(says(&mut next, "return sessionStorage.a;"), "2");
    let mut elsewhere = open::<E>(&storage, PAGE);
    assert_eq!(says(&mut elsewhere, "return sessionStorage.length;"), "0");
}

fn a_forgotten_site_closes_its_databases<E: ScriptEngine>() {
    let storage = PageStorage::default();
    let mut page = open::<E>(&storage, PAGE);
    page.eval(LISTEN).unwrap();
    page.eval(
        "localStorage.a = 1;
         var open = indexedDB.open('db');
         open.onupgradeneeded = function() { open.result.createObjectStore('s').put('long text', 1); };
         open.onsuccess = function() {
             var db = open.result, running = db.transaction('s', 'readwrite');
             running.objectStore('s').get(1).onsuccess = function() { told.push('read ' + this.result); };
             running.onabort = function() { told.push('abort ' + running.error.name); };
             db.onclose = function() {
                 told.push('close');
                 try { db.transaction('s'); } catch (e) { told.push(e.name); }
                 indexedDB.databases().then(function(all) { told.push(all.length); });
             };
         };",
    )
    .unwrap();
    for now in 1..20 {
        page.run_timers(1, f64::from(now)).unwrap();
        if says(&mut page, "return told.length;") != "0" {
            break;
        }
    }
    assert_eq!(says(&mut page, "return told.splice(0).join();"), "read long text");
    let held = storage.held().unwrap()["https://site.test"];
    assert!(held.databases > 20 && held.local.items == 1, "{held:?}");

    page.eval("running = open.result.transaction('s'); running.onabort = function() { told.push('abort ' + running.error.name); };")
        .unwrap();
    storage.forget(|key| key.origin == "https://site.test").unwrap();
    assert!(storage.held().unwrap().is_empty());
    for now in 20..30 {
        page.run_timers(64, f64::from(now)).unwrap();
    }
    let told = says(&mut page, "return told.join(' ');");
    assert!(told.contains("close InvalidStateError 0"), "{told}");
    assert!(told.contains(",,,,local,true,false,StorageEvent"), "{told}");
    assert_eq!(says(&mut page, "return localStorage.length;"), "0");
}

fn pages_learn_how_much_room_they_have<E: ScriptEngine>() {
    let limits = Limits { local: 100, databases: 1000, ..Limits::default() };
    let storage = PageStorage::in_memory(limits);
    let mut page = open::<E>(&storage, PAGE);
    page.eval(
        "window.told = []; localStorage.a = '123';
         var storage = navigator.storage;
         told.push(storage === navigator.storage, storage instanceof StorageManager);
         storage.estimate().then(function(held) { told.push(held.usage + ' of ' + held.quota); })
             .then(storage.persisted.bind(storage)).then(function(kept) { told.push(kept); })
             .then(storage.persist.bind(storage)).then(function(kept) { told.push(kept); })
             .then(storage.persist).catch(function(e) { told.push(e.name); });",
    )
    .unwrap();
    page.run_timers(64, 1.0).unwrap();
    let said = says(&mut page, "return told.join();");
    assert_eq!(said, "true,true,8 of 1200,false,false,TypeError");
    let mut plain = open::<E>(&storage, "http://site.test/");
    let said = says(&mut plain, "return ['storage' in navigator, 'StorageManager' in window].join();");
    assert_eq!(said, "false,false");
}

fn events_can_be_made_by_hand<E: ScriptEngine>() {
    let mut page = open::<E>(&PageStorage::default(), PAGE);
    let said = says(
        &mut page,
        r"var said = [], e = new StorageEvent('x', { key: 1, url: 'u', storageArea: localStorage });
          said.push(e.key, e.oldValue, e.url, e.storageArea === localStorage, e.isTrusted);
          e.initStorageEvent('y', true, false, 'k', null, 'n');
          said.push(e.type, e.bubbles, e.key, e.newValue, e.url, e.storageArea);
          e = document.createEvent('StorageEvent'); said.push(e.key, e.type);
          try { new StorageEvent('x', { storageArea: {} }); } catch (e) { said.push(e.name); }
          return said.join('|');",
    );
    assert_eq!(
        said,
        "1||u|true|false|y|true|k|n||||".to_owned() + "|TypeError"
    );
}

macro_rules! on_both {
    ($($name:ident)*) => {
        mod boa {
            $(#[test] fn $name() { super::$name::<script_engine_boa::BoaEngine>(); })*
        }
        mod nova {
            $(#[test] fn $name() { super::$name::<script_engine_nova::NovaEngine>(); })*
        }
    };
}

on_both! {
    both_areas_are_maps
    what_the_interface_has_hides_items
    wrong_calls_are_refused
    a_full_area_throws
    a_page_without_an_origin_may_not_store
    pages_hear_of_each_other
    frames_of_a_window_share_its_session
    a_forgotten_site_closes_its_databases
    pages_learn_how_much_room_they_have
    events_can_be_made_by_hand
}
