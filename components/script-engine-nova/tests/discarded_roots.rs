#![cfg(target_pointer_width = "64")]

use script_engine_api::{CallCx, NativeFn, RealmId, ScriptEngine};
use script_engine_nova::NovaEngine;

struct Reflector;
impl<E: ScriptEngine> NativeFn<E> for Reflector {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        cx.reflector_for(17)
    }
}

struct Discard;
impl<E: ScriptEngine> NativeFn<E> for Discard {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let target = cx.arg(0);
        let realm: RealmId = cx.value_to_string(&target)?.parse().unwrap();
        E::discard_realm_from_call(cx, realm).unwrap();
        Ok(cx.undefined())
    }
}

fn check_discard(from_call: bool) {
    let mut engine = NovaEngine::new().unwrap();
    let child = engine.create_realm().unwrap();
    engine
        .set_function_in_realm::<Reflector>(child, "reflector", 0)
        .unwrap();
    let object = engine.eval_in_realm(child, "reflector()").unwrap();
    engine.set_global("held", &object).unwrap();
    drop(object);
    engine
        .eval("var weak = new WeakRef(held); held = null")
        .unwrap();
    engine.root_reflectors_in_realm(child, &[17]).unwrap();
    engine.pump_microtasks();
    engine.force_gc();
    let alive = engine.eval("weak.deref() !== undefined").unwrap();
    assert_eq!(engine.value_to_string(&alive).unwrap(), "true");
    engine.pump_microtasks();
    if from_call {
        engine.set_function::<Discard>("discard", 1).unwrap();
        engine.eval(&format!("discard({child})")).unwrap();
    } else {
        engine.discard_realm(child).unwrap();
    }
    engine.force_gc();
    engine.force_gc();
    let cleared = engine.eval("weak.deref() === undefined").unwrap();
    assert_eq!(engine.value_to_string(&cleared).unwrap(), "true");
}

#[test]
fn discard_releases_the_realms_reflector_roots() {
    check_discard(false);
}

#[test]
fn callback_discard_releases_the_realms_reflector_roots() {
    check_discard(true);
}

#[test]
fn failed_initialization_releases_the_realms_reflector_roots() {
    use script_engine_api::RealmError;
    use std::rc::Rc;

    struct Fail;
    impl<E: ScriptEngine> NativeFn<E> for Fail {
        fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
            let mut escaped = None;
            let result = E::create_realm_from_call(cx, Rc::new(()), |child| {
                let id = child.current_realm();
                child.root_reflector_in_realm(id, 17)?;
                escaped = Some(child.reflector_for_in_realm(id, 17)?);
                Err(RealmError::Refused("initialization failed"))
            });
            assert!(matches!(
                result,
                Err(RealmError::Refused("initialization failed"))
            ));
            Ok(escaped.unwrap())
        }
    }

    let mut engine = NovaEngine::new().unwrap();
    engine.set_function::<Fail>("fail", 0).unwrap();
    engine.eval("var weak = new WeakRef(fail())").unwrap();
    engine.pump_microtasks();
    engine.force_gc();
    engine.force_gc();
    let cleared = engine.eval("weak.deref() === undefined").unwrap();
    assert_eq!(engine.value_to_string(&cleared).unwrap(), "true");
}
