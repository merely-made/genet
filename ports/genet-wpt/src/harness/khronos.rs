use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

#[derive(Default)]
pub(crate) struct KhronosCapture {
    pub(crate) result: Option<Result<String, String>>,
}

impl KhronosCapture {
    pub(super) fn install<E: ScriptEngine>(rt: &mut Runtime<E>) -> Result<(), String> {
        rt.eval(include_str!("../webgl_census/reporter.js"))
            .map(|_| ())
            .map_err(|error| format!("install the Khronos reporter: {error:?}"))?;
        #[cfg(all(test, feature = "webgl-tests"))]
        crate::webgl_census::diagnostics::observe(rt)?;
        Ok(())
    }

    pub(super) fn read<E: ScriptEngine>(&mut self, rt: &mut Runtime<E>) {
        self.result = Some(
            rt.eval("globalThis.__genetReadKhronosReport()")
                .and_then(|value| rt.value_to_string(&value))
                .map_err(|error| format!("read the Khronos reporter: {error:?}")),
        );
    }
}
