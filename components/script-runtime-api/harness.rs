use std::cell::RefCell;

use script_engine_api::{CallCx, NativeFn, ScriptEngine};

use crate::HostState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestResult {
    pub name: String,
    pub status: i64,
    pub message: Option<String>,
}

impl TestResult {
    pub fn passed(&self) -> bool {
        self.status == 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessCompletion {
    pub status: i64,
    pub message: Option<String>,
}

pub(crate) fn install_report_sink<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<ReportResult>("__reportResult", 3)?;
    engine.set_function::<ReportCompletion>("__reportHarnessCompletion", 2)?;
    engine.set_function::<ClearResults>("__clearHarnessResults", 0)
}

pub(crate) fn bridge_source() -> &'static str {
    BRIDGE_JS
}

struct ReportResult;
impl<E: ScriptEngine> NativeFn<E> for ReportResult {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let name_v = cx.arg(0);
        let name = cx.value_to_string(&name_v)?;
        let status_v = cx.arg(1);
        let status = cx.value_to_string(&status_v)?.parse::<i64>().unwrap_or(-1);
        let message_v = cx.arg(2);
        let message = match cx.value_to_string(&message_v)?.as_str() {
            "null" | "undefined" | "" => None,
            other => Some(other.to_string()),
        };
        if let Some(data) = cx.host_data() {
            if let Some(cell) = data.downcast_ref::<RefCell<HostState>>() {
                cell.borrow_mut().results.push(TestResult {
                    name,
                    status,
                    message,
                });
            }
        }
        Ok(cx.undefined())
    }
}

struct ClearResults;
impl<E: ScriptEngine> NativeFn<E> for ClearResults {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        if let Some(data) = cx.host_data() {
            if let Some(cell) = data.downcast_ref::<RefCell<HostState>>() {
                cell.borrow_mut().results.clear();
            }
        }
        Ok(cx.undefined())
    }
}

struct ReportCompletion;
impl<E: ScriptEngine> NativeFn<E> for ReportCompletion {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let status_v = cx.arg(0);
        let status = cx.value_to_string(&status_v)?.parse::<i64>().unwrap_or(-1);
        let message_v = cx.arg(1);
        let message = match cx.value_to_string(&message_v)?.as_str() {
            "null" | "undefined" | "" => None,
            other => Some(other.to_string()),
        };
        if let Some(data) = cx.host_data() {
            if let Some(cell) = data.downcast_ref::<RefCell<HostState>>() {
                cell.borrow_mut().harness_completion = Some(HarnessCompletion { status, message });
            }
        }
        Ok(cx.undefined())
    }
}

const BRIDGE_JS: &str = r#"
setup({ output: false });
(function(report, clear, complete, stringify) {
  add_result_callback(function(test) {
    report(stringify(test.name), stringify(test.status), stringify(test.message));
  });
  add_completion_callback(function(tests, status) {
    clear();
    for (var i = 0; i < tests.length; i++) {
      report(stringify(tests[i].name), stringify(tests[i].status), stringify(tests[i].message));
    }
    complete(stringify(status.status), stringify(status.message));
  });
})(__reportResult, __clearHarnessResults, __reportHarnessCompletion, String);
"#;
