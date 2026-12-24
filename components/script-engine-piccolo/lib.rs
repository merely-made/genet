use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gc_arena::lock::RefLock;
use gc_arena::{Collect, Gc, GcWeak, Rootable};
use didgeridoo::memory::Counted;
use didgeridoo::userdata::UserDataInner;
use didgeridoo::{
    drive, Callback, CallbackReturn, Closure, Context, DriveError, DriveLimits, Error, Executor, IntoValue, Lua, Singleton,
    StashedExecutor, StashedValue, UserData, Value, Variadic,
};
use script_engine_api::{
    BoundedEvalError, Budget, CallCx, ExecutionCapabilities, HostData, NativeFn, PromiseToken, PumpOutcome, ReflectorData, ScriptEngine,
    ScriptEngineLive,
};

#[derive(Collect)]
#[collect(no_drop)]
struct ReflectorCache<'gc> {
    map: Gc<'gc, Counted<RefLock<HashMap<u64, GcWeak<'gc, UserDataInner<'gc>>>>>>,
}

impl<'gc> Singleton<'gc> for ReflectorCache<'gc> {
    fn create(ctx: Context<'gc>) -> Self {
        ReflectorCache {
            map: ctx.alloc(RefLock::new(HashMap::new())),
        }
    }
}

struct PromiseTokenData(PromiseToken);

struct HostSlot {
    data: RefCell<Option<HostData>>,
    next_token: Cell<u64>,
    waiters: RefCell<HashMap<PromiseToken, StashedExecutor>>,
    settled: RefCell<HashMap<PromiseToken, Result<StashedValue, StashedValue>>>,
    runnable: RefCell<Vec<StashedExecutor>>,
}

impl HostSlot {
    fn new() -> Self {
        Self {
            data: RefCell::new(None),
            next_token: Cell::new(0),
            waiters: RefCell::new(HashMap::new()),
            settled: RefCell::new(HashMap::new()),
            runnable: RefCell::new(Vec::new()),
        }
    }

    fn mint_token(&self) -> PromiseToken {
        let token = self.next_token.get();
        self.next_token.set(token + 1);
        token
    }
}

fn value_to_lua_string<'gc>(ctx: Context<'gc>, value: Value<'gc>) -> String {
    match value.into_string(ctx) {
        Some(s) => std::string::String::from_utf8_lossy(s.as_bytes()).into_owned(),
        None => value.display().to_string(),
    }
}

pub struct PiccoloEngine {
    lua: Lua,
    slot: Rc<HostSlot>,
    max_heap_bytes: usize,
}

const FUEL_PER_STEP: u64 = 4096;

impl PiccoloEngine {
    #[must_use]
    pub fn with_heap_ceiling(mut self, bytes: usize) -> Self {
        self.max_heap_bytes = bytes;
        self
    }
}

pub struct PiccoloCallCx<'gc> {
    ctx: Context<'gc>,
    slot: Rc<HostSlot>,
    args: Vec<StashedValue>,
}

impl PiccoloCallCx<'_> {
    fn make_reflector_value(&self, data: ReflectorData) -> StashedValue {
        let ud = UserData::new_static(&self.ctx, data);
        self.ctx.stash(Value::UserData(ud))
    }
}

impl CallCx for PiccoloCallCx<'_> {
    type Value = StashedValue;
    type Error = String;

    fn error(&mut self, message: &str) -> Self::Error {
        message.to_string()
    }

    fn arg(&mut self, i: usize) -> Self::Value {
        match self.args.get(i) {
            Some(v) => v.clone(),
            None => self.ctx.stash(Value::Nil),
        }
    }

    fn host_data(&self) -> Option<HostData> {
        self.slot.data.borrow().clone()
    }

    fn value_to_string(&mut self, value: &Self::Value) -> Result<String, Self::Error> {
        let v = self.ctx.fetch(value);
        Ok(value_to_lua_string(self.ctx, v))
    }

    fn value_to_number(&mut self, _value: &Self::Value) -> Result<f64, Self::Error> {
        Err("WebGL numeric values are unavailable in the Lua backend".to_string())
    }

    fn copy_float32_array(&mut self, _value: &Self::Value) -> Result<Vec<f32>, Self::Error> {
        Err("Float32Array is unavailable in the Lua backend".to_string())
    }

    fn copy_uint8_array(&mut self, _value: &Self::Value) -> Result<Vec<u8>, Self::Error> {
        Err("Uint8Array is unavailable in the Lua backend".to_string())
    }

    fn reflector_data(&mut self, value: &Self::Value) -> Option<ReflectorData> {
        match self.ctx.fetch(value) {
            Value::UserData(ud) => ud.downcast_static::<u64>().ok().copied(),
            _ => None,
        }
    }

    fn make_reflector(&mut self, data: ReflectorData) -> Result<Self::Value, Self::Error> {
        Ok(self.make_reflector_value(data))
    }

    fn reflector_for(&mut self, data: ReflectorData) -> Result<Self::Value, Self::Error> {
        let ctx = self.ctx;
        let cache = ctx.singleton::<Rootable![ReflectorCache<'_>]>();
        if let Some(inner) = cache
            .map
            .borrow()
            .get(&data)
            .and_then(|weak| weak.upgrade(&ctx))
        {
            let ud = UserData::from_inner(inner);
            return Ok(ctx.stash(Value::UserData(ud)));
        }
        let ud = UserData::new_static(&ctx, data);
        Counted::write(&ctx, cache.map)
            .unlock()
            .borrow_mut()
            .insert(data, Gc::downgrade(ud.into_inner()));
        Ok(ctx.stash(Value::UserData(ud)))
    }

    fn make_string(&mut self, s: &str) -> Result<Self::Value, Self::Error> {
        let js = didgeridoo::String::from_slice(&self.ctx, s);
        Ok(self.ctx.stash(Value::String(js)))
    }

    fn make_null(&mut self) -> Self::Value {
        self.ctx.stash(Value::Nil)
    }

    fn undefined(&mut self) -> Self::Value {
        self.ctx.stash(Value::Nil)
    }

    fn new_host_promise(&mut self) -> Result<(Self::Value, PromiseToken), Self::Error> {
        let token = self.slot.mint_token();
        let ud = UserData::new_static(&self.ctx, PromiseTokenData(token));
        Ok((self.ctx.stash(Value::UserData(ud)), token))
    }
}

fn install_await(ctx: Context<'_>, slot: Rc<HostSlot>) {
    let await_cb = Callback::from_fn(&ctx, move |ctx, exec, mut stack| {
        let arg0 = if stack.is_empty() {
            Value::Nil
        } else {
            stack[0]
        };
        let token = match arg0 {
            Value::UserData(ud) => match ud.downcast_static::<PromiseTokenData>() {
                Ok(p) => p.0,
                Err(_) => {
                    return Err("await: argument is not a host promise"
                        .into_value(ctx)
                        .into());
                },
            },
            _ => {
                return Err("await: argument is not a host promise"
                    .into_value(ctx)
                    .into());
            },
        };
        stack.clear();
        if let Some(outcome) = slot.settled.borrow_mut().remove(&token) {
            return match outcome {
                Ok(v) => {
                    stack.push_back(ctx.fetch(&v));
                    Ok(CallbackReturn::Return)
                },
                Err(e) => Err(ctx.fetch(&e).into()),
            };
        }
        slot.waiters
            .borrow_mut()
            .insert(token, ctx.stash(exec.executor()));
        Ok(CallbackReturn::Yield {
            to_thread: None,
            then: None,
        })
    });
    ctx.set_global("await", await_cb);
}

impl PiccoloEngine {
    fn take_first(&mut self, executor: &StashedExecutor) -> Result<StashedValue, String> {
        self.lua
            .try_enter(|ctx| {
                let ex = ctx.fetch(executor);
                let vals = match ex.take_result::<Variadic<Vec<Value>>>(ctx) {
                    Ok(inner) => inner?,
                    Err(_bad_mode) => return Ok(ctx.stash(Value::Nil)),
                };
                let first = vals.0.into_iter().next().unwrap_or(Value::Nil);
                Ok(ctx.stash(first))
            })
            .map_err(|e| e.to_string())
    }
}

impl ScriptEngine for PiccoloEngine {
    fn execution_capabilities() -> ExecutionCapabilities {
        ExecutionCapabilities { bounded_eval_vm: true, ..ExecutionCapabilities::default() }
    }
    type Value = StashedValue;
    type Error = String;
    type CallCx<'a> = PiccoloCallCx<'a>;

    fn new() -> Result<Self, Self::Error> {
        let mut engine = Self {
            lua: Lua::full(),
            slot: Rc::new(HostSlot::new()),
            max_heap_bytes: usize::MAX,
        };
        let slot = engine.slot.clone();
        engine.lua.enter(|ctx| install_await(ctx, slot));
        Ok(engine)
    }

    fn eval(&mut self, source: &str) -> Result<Self::Value, Self::Error> {
        let src = source.as_bytes().to_vec();
        let executor: StashedExecutor = self
            .lua
            .try_enter(|ctx| {
                let closure = Closure::load(ctx, None, &src[..])?;
                Ok(ctx.stash(Executor::start(ctx, closure.into(), ())))
            })
            .map_err(|e| e.to_string())?;
        self.lua.finish(&executor).map_err(|e| format!("{e:?}"))?;
        self.take_first(&executor)
    }

    fn eval_bounded(&mut self, source: &str, budget: Budget) -> Result<Self::Value, BoundedEvalError<Self::Error>> {
        if budget == Budget::Steps(0) {
            return Err(BoundedEvalError::Engine("script budget exhausted before execution".to_owned()));
        }
        let src = source.as_bytes().to_vec();
        let executor: StashedExecutor = self
            .lua
            .try_enter(|ctx| {
                let closure = Closure::load(ctx, None, &src[..])?;
                Ok(ctx.stash(Executor::start(ctx, closure.into(), ())))
            })
            .map_err(|e| BoundedEvalError::Engine(e.to_string()))?;

        let max_ops = match budget {
            Budget::Unbounded => None,
            Budget::Steps(n) => Some(n.saturating_mul(FUEL_PER_STEP)),
        };
        let limits = DriveLimits { max_ops, max_heap_bytes: self.max_heap_bytes };
        drive(&mut self.lua, &executor, limits).map_err(|e| {
            BoundedEvalError::Engine(match e {
                DriveError::OutOfFuel { max_ops } => format!(
                    "script budget exhausted after {} steps (~{max_ops} fuel)",
                    max_ops / FUEL_PER_STEP
                ),
                DriveError::OverHeap { max_heap_bytes } => {
                    format!("script heap ceiling of {max_heap_bytes} bytes exceeded")
                },
                DriveError::Runtime(message) => message,
            })
        })?;
        self.take_first(&executor).map_err(BoundedEvalError::Engine)
    }

    fn value_to_string(&mut self, value: &Self::Value) -> Result<String, Self::Error> {
        Ok(self.lua.enter(|ctx| {
            let v = ctx.fetch(value);
            value_to_lua_string(ctx, v)
        }))
    }

    fn set_global(&mut self, name: &str, value: &Self::Value) -> Result<(), Self::Error> {
        self.lua.enter(|ctx| {
            let v = ctx.fetch(value);
            let key = didgeridoo::String::from_slice(&ctx, name.as_bytes());
            ctx.globals().set(ctx, key, v).expect("string table key");
        });
        Ok(())
    }

    fn set_host_data(&mut self, data: HostData) {
        *self.slot.data.borrow_mut() = Some(data);
    }

    fn set_function<F: NativeFn<Self>>(
        &mut self,
        name: &str,
        _length: usize,
    ) -> Result<(), Self::Error> {
        let slot = self.slot.clone();
        self.lua.enter(|ctx| {
            let callback = Callback::from_fn(&ctx, move |ctx, _exec, mut stack| {
                let args: Vec<StashedValue> =
                    (0..stack.len()).map(|i| ctx.stash(stack[i])).collect();
                stack.clear();
                let mut cx = PiccoloCallCx {
                    ctx,
                    slot: slot.clone(),
                    args,
                };
                match F::call(&mut cx) {
                    Ok(ret) => {
                        let v = ctx.fetch(&ret);
                        stack.push_back(v);
                        Ok(CallbackReturn::Return)
                    },
                    Err(msg) => {
                        let s = didgeridoo::String::from_slice(&ctx, msg.as_bytes());
                        Err(Value::String(s).into())
                    },
                }
            });
            let key = didgeridoo::String::from_slice(&ctx, name.as_bytes());
            ctx.globals()
                .set(ctx, key, callback)
                .expect("string table key");
        });
        Ok(())
    }

    fn pump(&mut self, budget: Budget) -> PumpOutcome {
        if matches!(budget, Budget::Steps(_)) {
            return PumpOutcome::UnsupportedBound;
        }
        loop {
            let next = self.slot.runnable.borrow_mut().pop();
            let Some(executor) = next else { break };
            let _ = self.lua.finish(&executor);
        }
        PumpOutcome::Quiescent
    }

    fn new_host_promise(&mut self) -> Result<(Self::Value, PromiseToken), Self::Error> {
        let token = self.slot.mint_token();
        let promise = self.lua.enter(|ctx| {
            let ud = UserData::new_static(&ctx, PromiseTokenData(token));
            ctx.stash(Value::UserData(ud))
        });
        Ok((promise, token))
    }

    fn settle_host_promise(
        &mut self,
        token: PromiseToken,
        outcome: Result<&Self::Value, &Self::Value>,
    ) -> Result<(), Self::Error> {
        let waiter = self.slot.waiters.borrow_mut().remove(&token);
        if let Some(executor) = waiter {
            self.lua.enter(|ctx| {
                let ex = ctx.fetch(&executor);
                match outcome {
                    Ok(v) => {
                        let value = ctx.fetch(v);
                        let _ = ex.resume(ctx, value);
                    },
                    Err(e) => {
                        let err: Error = ctx.fetch(e).into();
                        let _ = ex.resume_err(&ctx, err);
                    },
                }
            });
            self.slot.runnable.borrow_mut().push(executor);
        } else {
            let stored = match outcome {
                Ok(v) => Ok(v.clone()),
                Err(e) => Err(e.clone()),
            };
            self.slot.settled.borrow_mut().insert(token, stored);
        }
        Ok(())
    }

    fn drain_dead_reflectors(&mut self) -> Vec<ReflectorData> {
        self.lua.enter(|ctx| {
            let cache = ctx.singleton::<Rootable![ReflectorCache<'_>]>();
            let mut map = Counted::write(&ctx, cache.map).unlock().borrow_mut();
            let mut dead = Vec::new();
            map.retain(|&data, weak| {
                if weak.upgrade(&ctx).is_some() {
                    true
                } else {
                    dead.push(data);
                    false
                }
            });
            dead
        })
    }
}

impl ScriptEngineLive for PiccoloEngine {
    fn make_reflector(&mut self, data: ReflectorData) -> Result<Self::Value, Self::Error> {
        Ok(self.lua.enter(|ctx| {
            let ud = UserData::new_static(&ctx, data);
            ctx.stash(Value::UserData(ud))
        }))
    }

    fn reflector_data(&mut self, value: &Self::Value) -> Option<ReflectorData> {
        self.lua.enter(|ctx| match ctx.fetch(value) {
            Value::UserData(ud) => ud.downcast_static::<u64>().ok().copied(),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflector_round_trip() {
        let mut engine = PiccoloEngine::new().unwrap();
        let v = engine.make_reflector(0xDEAD_BEEF).unwrap();
        assert_eq!(engine.reflector_data(&v), Some(0xDEAD_BEEF));
        let other = engine.eval("return {}").unwrap();
        assert_eq!(engine.reflector_data(&other), None);
    }

    #[test]
    fn value_surface() {
        let mut engine = PiccoloEngine::new().unwrap();
        let v = engine.eval("return 'a' .. (1 + 2)").unwrap();
        assert_eq!(engine.value_to_string(&v).unwrap(), "a3");
    }

    #[test]
    fn eval_bounded_runs_a_normal_script_to_completion() {
        assert!(PiccoloEngine::execution_capabilities().bounded_eval_vm);
        assert!(!PiccoloEngine::execution_capabilities().bounded_pump_jobs);
        let mut engine = PiccoloEngine::new().unwrap();
        assert_eq!(engine.pump(Budget::Steps(1)), PumpOutcome::UnsupportedBound);
        let v = engine
            .eval_bounded(
                "local s = 0 for i = 1, 100 do s = s + i end return s",
                Budget::Steps(1000),
            )
            .unwrap();
        assert_eq!(engine.value_to_string(&v).unwrap(), "5050");
    }

    #[test]
    fn eval_bounded_stops_a_runaway_instead_of_hanging() {
        let mut engine = PiccoloEngine::new().unwrap();
        let err = engine
            .eval_bounded("while true do end", Budget::Steps(50))
            .unwrap_err();
        assert!(
            matches!(&err, BoundedEvalError::Engine(message) if message.contains("budget exhausted")),
            "a runaway script must exhaust its fuel, got: {err:?}"
        );
        let v = engine
            .eval_bounded("return 1 + 1", Budget::Steps(100))
            .unwrap();
        assert_eq!(engine.value_to_string(&v).unwrap(), "2");
    }

    #[test]
    fn heap_ceiling_refuses_a_growing_table() {
        let grow = "local t = {} local i = 0 while true do i = i + 1 t[i] = {} end";
        let mut engine = PiccoloEngine::new().unwrap().with_heap_ceiling(1 << 20);
        let err = engine.eval_bounded(grow, Budget::Steps(100_000)).unwrap_err();
        assert!(
            matches!(&err, BoundedEvalError::Engine(m) if m.contains("heap ceiling of 1048576 bytes")),
            "got: {err:?}"
        );
    }

    #[test]
    fn default_engine_has_no_heap_ceiling() {
        let grow = "local t = {} local i = 0 while true do i = i + 1 t[i] = {} end";
        let mut engine = PiccoloEngine::new().unwrap();
        let err = engine.eval_bounded(grow, Budget::Steps(300)).unwrap_err();
        assert!(
            matches!(&err, BoundedEvalError::Engine(m) if m.contains("budget exhausted after 300 steps")),
            "fuel, not heap, must stop it: {err:?}"
        );
    }

    #[test]
    fn global_reflector_is_reachable_from_lua() {
        let mut engine = PiccoloEngine::new().unwrap();
        let reflector = engine.make_reflector(0x1234).unwrap();
        engine.set_global("node", &reflector).unwrap();

        let from_lua = engine.eval("return node").unwrap();
        assert_eq!(engine.reflector_data(&from_lua), Some(0x1234));
    }

    #[test]
    fn dynamic_registration_names_survive_input_drop() {
        struct Marker;
        impl NativeFn<PiccoloEngine> for Marker {
            fn call(cx: &mut PiccoloCallCx<'_>) -> Result<StashedValue, String> {
                Ok(cx.undefined())
            }
        }

        for i in 0..16 {
            let mut engine = PiccoloEngine::new().unwrap();
            let value = engine.eval("return 42").unwrap();
            let global_name = format!("temporaryGlobal{i}");
            let function_name = format!("temporaryFunction{i}");
            engine.set_global(&global_name, &value).unwrap();
            engine.set_function::<Marker>(&function_name, 0).unwrap();
            drop(global_name);
            drop(function_name);
            let result = engine
                .eval(&format!(
                    "return temporaryGlobal{i} == 42 and type(temporaryFunction{i}) == 'function'"
                ))
                .unwrap();
            assert_eq!(engine.value_to_string(&result).unwrap(), "true");
        }
    }

    #[test]
    fn native_fn_reaches_host_data_and_reflector_arg() {
        use std::cell::RefCell;
        use std::rc::Rc;

        type Sink = RefCell<Vec<(ReflectorData, String)>>;
        let sink: Rc<Sink> = Rc::new(RefCell::new(Vec::new()));

        let mut engine = PiccoloEngine::new().unwrap();
        engine.set_host_data(sink.clone());

        struct SetText;
        impl NativeFn<PiccoloEngine> for SetText {
            fn call(cx: &mut PiccoloCallCx<'_>) -> Result<StashedValue, String> {
                let node = cx.arg(0);
                let text = cx.arg(1);
                let id = cx.reflector_data(&node).unwrap_or(0);
                let text = cx.value_to_string(&text)?;
                if let Some(data) = cx.host_data() {
                    if let Some(sink) = data.downcast_ref::<Sink>() {
                        sink.borrow_mut().push((id, text));
                    }
                }
                Ok(cx.undefined())
            }
        }
        engine.set_function::<SetText>("setText", 2).unwrap();

        let node = engine.make_reflector(0x42).unwrap();
        engine.set_global("node", &node).unwrap();
        engine.eval("setText(node, 'hello from Lua')").unwrap();

        assert_eq!(*sink.borrow(), vec![(0x42, "hello from Lua".to_string())]);
    }

    #[test]
    fn reflector_for_is_canonical() {
        struct Canonical;
        impl NativeFn<PiccoloEngine> for Canonical {
            fn call(cx: &mut PiccoloCallCx<'_>) -> Result<StashedValue, String> {
                cx.reflector_for(0x99)
            }
        }
        let mut engine = PiccoloEngine::new().unwrap();
        engine.set_function::<Canonical>("canonical", 0).unwrap();

        let same = engine.eval("return canonical() == canonical()").unwrap();
        assert_eq!(engine.value_to_string(&same).unwrap(), "true");
    }

    #[test]
    fn reflector_for_reports_death_after_gc() {
        struct Canonical;
        impl NativeFn<PiccoloEngine> for Canonical {
            fn call(cx: &mut PiccoloCallCx<'_>) -> Result<StashedValue, String> {
                cx.reflector_for(0x42)
            }
        }
        let mut engine = PiccoloEngine::new().unwrap();
        engine.set_function::<Canonical>("canonical", 0).unwrap();

        engine.eval("x = canonical()").unwrap();
        assert!(engine.drain_dead_reflectors().is_empty());

        engine.eval("x = nil").unwrap();
        engine.lua.gc_collect();
        engine.lua.gc_collect();
        assert_eq!(engine.drain_dead_reflectors(), vec![0x42]);

        assert!(engine.drain_dead_reflectors().is_empty());
    }

    #[test]
    fn null_and_undefined_are_nil() {
        let mut engine = PiccoloEngine::new().unwrap();
        let nil = engine.eval("return nil").unwrap();
        assert_eq!(engine.value_to_string(&nil).unwrap(), "nil");
    }

    #[test]
    fn host_promise_bridges_lua_await() {
        let mut engine = PiccoloEngine::new().unwrap();

        let (promise, token) = engine.new_host_promise().unwrap();
        engine.set_global("p", &promise).unwrap();
        engine.eval("out = 'pending'; out = await(p)").unwrap();
        let parked = engine.eval("return out").unwrap();
        assert_eq!(engine.value_to_string(&parked).unwrap(), "pending");

        let resolution = engine.eval("return 'resolved!'").unwrap();
        engine.settle_host_promise(token, Ok(&resolution)).unwrap();
        engine.pump_microtasks();
        let resumed = engine.eval("return out").unwrap();
        assert_eq!(engine.value_to_string(&resumed).unwrap(), "resolved!");

        let (promise2, token2) = engine.new_host_promise().unwrap();
        engine.set_global("q", &promise2).unwrap();
        engine
            .eval("err = 'none'; local ok, e = pcall(function() return await(q) end); if not ok then err = e end")
            .unwrap();
        let reason = engine.eval("return 'boom'").unwrap();
        engine.settle_host_promise(token2, Err(&reason)).unwrap();
        engine.pump_microtasks();
        let caught = engine.eval("return err").unwrap();
        assert_eq!(engine.value_to_string(&caught).unwrap(), "boom");

        let (promise3, token3) = engine.new_host_promise().unwrap();
        engine.set_global("r", &promise3).unwrap();
        let early = engine.eval("return 'early'").unwrap();
        engine.settle_host_promise(token3, Ok(&early)).unwrap();
        engine.eval("got = await(r)").unwrap();
        let got = engine.eval("return got").unwrap();
        assert_eq!(engine.value_to_string(&got).unwrap(), "early");

        engine.settle_host_promise(token, Ok(&resolution)).unwrap();
    }
}
