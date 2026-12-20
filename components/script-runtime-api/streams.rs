use script_engine_api::{CallCx, NativeFn, ScriptEngine};

struct PerformPromiseThen;

impl<E: ScriptEngine> NativeFn<E> for PerformPromiseThen {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let promise = cx.arg(0);
        let on_fulfilled = cx.arg(1);
        let on_rejected = cx.arg(2);
        cx.perform_promise_then(&promise, &on_fulfilled, &on_rejected)?;
        Ok(cx.undefined())
    }
}

pub(crate) fn install_streams_surface<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.eval("Object.defineProperty(globalThis, '__streamsPerformPromiseThen', { value: undefined, writable: true, configurable: true });")?;
    engine.set_function::<PerformPromiseThen>("__streamsPerformPromiseThen", 3)?;
    engine.eval(STREAMS_BOOTSTRAP)?;
    Ok(())
}

pub(crate) fn finish_streams_install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.eval("delete globalThis.__streamsFetch; delete globalThis.__finishStreamsClone")?;
    Ok(())
}

const STREAMS_BOOTSTRAP: &str = concat!(
    "(function () { 'use strict';\n",
    include_str!("streams/core.js"),
    include_str!("streams/readable.js"),
    include_str!("streams/writable.js"),
    include_str!("streams/piping.js"),
    r#"
  var bridge = Core.record();
  bridge.core = Core; bridge.readable = ReadableOps;
  bridge.writable = WritableOps; bridge.piping = PipingOps;
  Core.define(globalThis, '__streamsFetch', {
    value: bridge, configurable: true, writable: false, enumerable: false
  });
  Core.define(globalThis, '__finishStreamsClone', {
    value: function (clone) {
      Core.clone = function (chunk) {
        var info;
        try { info = Core.viewInfo(chunk); } catch (_) {}
        if (info !== undefined) {
          var bytes = Core.copyBytes(new Core.Uint8Array(info.buffer));
          return Core.view(info.kind, Core.viewInfo(bytes).buffer, info.byteOffset, info.byteLength);
        }
        return Core.call(clone, undefined, [chunk]);
      };
      var transforms = Core.sharedMap('transformSlots');
      return function (value) {
        return ReadableOps.isReadable(value) || WritableOps.isWritable(value) ||
          Core.has(transforms, value);
      };
    }, configurable: true, writable: false, enumerable: false
  });
})();
"#
);
