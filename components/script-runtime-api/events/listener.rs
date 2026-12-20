use super::{CallCx, NativeFn, ScriptEngine};

pub(super) struct ListenerRealm;

impl<E: ScriptEngine> NativeFn<E> for ListenerRealm {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let callback = cx.arg(0);
        match cx.function_realm(&callback) {
            Some(realm) => cx.make_string(&realm.to_string()),
            None => Ok(cx.undefined()),
        }
    }
}
