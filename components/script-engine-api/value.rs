use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use crate::Budget;

#[derive(Clone, Debug, PartialEq)]
pub enum ScriptValue {
    Unit,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<ScriptValue>),
    Map(BTreeMap<String, ScriptValue>),
}

impl ScriptValue {
    pub fn as_float(&self) -> Option<f64> {
        match self {
            Self::Float(value) => Some(*value),
            Self::Int(value) => Some(*value as f64),
            _ => None,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Unit => "unit",
            Self::Bool(_) => "bool",
            Self::Int(_) => "int",
            Self::Float(_) => "float",
            Self::Str(_) => "string",
            Self::List(_) => "list",
            Self::Map(_) => "map",
        }
    }
}

pub type HostFunction = Arc<dyn Fn(&[ScriptValue]) -> Result<ScriptValue, String> + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValueError {
    Budget,
    Heap { max_bytes: usize },
    Script(String),
    Host(String),
    Value(String),
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Budget => f.write_str("the script ran past its budget"),
            Self::Heap { max_bytes } => {
                write!(f, "the script used more than {max_bytes} bytes of memory")
            },
            Self::Script(message) => write!(f, "script error: {message}"),
            Self::Host(message) => write!(f, "host function refused: {message}"),
            Self::Value(message) => write!(f, "value not carried: {message}"),
        }
    }
}

impl std::error::Error for ValueError {}

pub trait ValueEngine {
    fn set_global(&mut self, name: &str, value: ScriptValue) -> Result<(), ValueError>;

    fn register(
        &mut self,
        name: &str,
        arity: usize,
        function: HostFunction,
    ) -> Result<(), ValueError>;

    fn eval(&mut self, source: &str, budget: Budget) -> Result<ScriptValue, ValueError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Toy {
        globals: BTreeMap<String, ScriptValue>,
        functions: BTreeMap<String, (usize, HostFunction)>,
    }

    impl ValueEngine for Toy {
        fn set_global(&mut self, name: &str, value: ScriptValue) -> Result<(), ValueError> {
            self.globals.insert(name.to_string(), value);
            Ok(())
        }

        fn register(
            &mut self,
            name: &str,
            arity: usize,
            function: HostFunction,
        ) -> Result<(), ValueError> {
            self.functions.insert(name.to_string(), (arity, function));
            Ok(())
        }

        fn eval(&mut self, source: &str, budget: Budget) -> Result<ScriptValue, ValueError> {
            if budget == Budget::Steps(0) {
                return Err(ValueError::Budget);
            }
            let (arity, function) = self
                .functions
                .get(source.trim())
                .ok_or_else(|| ValueError::Script(format!("no function `{source}`")))?;
            let args: Vec<ScriptValue> = ["a", "b"]
                .iter()
                .take(*arity)
                .map(|name| {
                    self.globals
                        .get(*name)
                        .cloned()
                        .unwrap_or(ScriptValue::Unit)
                })
                .collect();
            function(&args).map_err(ValueError::Host)
        }
    }

    fn pow() -> HostFunction {
        Arc::new(|args: &[ScriptValue]| {
            let (Some(x), Some(y)) = (args[0].as_float(), args[1].as_float()) else {
                return Err(format!(
                    "pow wants floats, got {} and {}",
                    args[0].kind(),
                    args[1].kind()
                ));
            };
            Ok(ScriptValue::Float(x.powf(y)))
        })
    }

    #[test]
    fn an_engine_is_usable_behind_a_trait_object() {
        let mut engine: Box<dyn ValueEngine> = Box::new(Toy::default());
        engine.set_global("a", ScriptValue::Int(2)).unwrap();
        engine.set_global("b", ScriptValue::Float(10.0)).unwrap();
        engine.register("pow", 2, pow()).unwrap();
        assert_eq!(
            engine.eval("pow", Budget::Steps(1)),
            Ok(ScriptValue::Float(1024.0))
        );
    }

    #[test]
    fn budget_script_and_host_failures_are_told_apart() {
        let mut engine = Toy::default();
        engine.register("pow", 2, pow()).unwrap();
        assert_eq!(
            engine.eval("pow", Budget::Steps(0)),
            Err(ValueError::Budget)
        );
        assert!(matches!(
            engine.eval("nothing", Budget::Unbounded),
            Err(ValueError::Script(_))
        ));
        engine
            .set_global("a", ScriptValue::Str("x".into()))
            .unwrap();
        engine.set_global("b", ScriptValue::Unit).unwrap();
        assert_eq!(
            engine.eval("pow", Budget::Unbounded),
            Err(ValueError::Host(
                "pow wants floats, got string and unit".into()
            ))
        );
    }

    #[test]
    fn maps_are_ordered() {
        let map = ScriptValue::Map(BTreeMap::from([
            ("b".to_string(), ScriptValue::Int(2)),
            ("a".to_string(), ScriptValue::Int(1)),
        ]));
        let ScriptValue::Map(entries) = map else {
            unreachable!()
        };
        assert_eq!(entries.keys().collect::<Vec<_>>(), ["a", "b"]);
    }
}
