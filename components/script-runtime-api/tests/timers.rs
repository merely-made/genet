use script_engine_api::ScriptEngine;
use script_runtime_api::{HostState, Runtime, SharedClock};

fn runtime<E: ScriptEngine>() -> (Runtime<E>, SharedClock) {
    let clock = SharedClock::from_reader(0.0, || 0.0);
    let rt = Runtime::with_clock(clock.clone()).expect("runtime");
    (rt, clock)
}

fn read<E: ScriptEngine>(rt: &mut Runtime<E>, expr: &str) -> String {
    let value = rt.eval(expr).expect("eval");
    rt.value_to_string(&value).expect("stringify")
}

fn turn<E: ScriptEngine>(rt: &mut Runtime<E>) -> usize {
    let now = rt.clock_elapsed_ms();
    rt.run_timers(64, now).expect("timers")
}

fn drain<E: ScriptEngine>(rt: &mut Runtime<E>, clock: &SharedClock) {
    for _ in 0..64 {
        let Some(delay) = rt.next_timer_delay().expect("delay") else {
            return;
        };
        clock.skip(delay);
        let now = rt.clock_elapsed_ms();
        rt.run_timers(1, now).expect("timer");
    }
}

fn delays_count_from_the_call<E: ScriptEngine>() {
    let (mut rt, clock) = runtime::<E>();
    clock.skip(5_000.0);
    rt.eval("var log = []; setTimeout(function() { log.push('first'); }, 100);")
        .unwrap();
    assert_eq!(rt.next_timer_delay().unwrap(), Some(100.0));
    assert_eq!(turn(&mut rt), 0);
    clock.skip(99.0);
    assert_eq!(turn(&mut rt), 0);
    clock.skip(1.0);
    assert_eq!(turn(&mut rt), 1);
    clock.skip(7_000.0);
    rt.eval("setTimeout(function() { log.push('second'); }, 100);")
        .unwrap();
    assert_eq!(turn(&mut rt), 0, "an idle page's clock kept running");
    clock.skip(100.0);
    assert_eq!(turn(&mut rt), 1);
    assert_eq!(read(&mut rt, "log.join()"), "first,second");
}

fn held_timers_move_only_with_the_host<E: ScriptEngine>() {
    let (mut rt, clock) = runtime::<E>();
    rt.hold_timers();
    rt.eval("var log = []; setTimeout(function() { log.push('held'); }, 100);")
        .unwrap();
    clock.skip(5_000.0);
    assert_eq!(rt.next_timer_delay().unwrap(), Some(100.0));
    assert_eq!(rt.run_timers(1, 99.0).unwrap(), 0);
    assert_eq!(rt.run_timers(1, 100.0).unwrap(), 1);
    rt.eval("setTimeout(function() { log.push('resumed'); }, 100);")
        .unwrap();
    clock.skip(5_000.0);
    assert_eq!(rt.timer_time_ms(), 100.0);
    rt.resume_timers();
    assert_eq!(turn(&mut rt), 0);
    clock.skip(100.0);
    assert_eq!(turn(&mut rt), 1);
    assert_eq!(read(&mut rt, "log.join()"), "held,resumed");
}

#[cfg(target_pointer_width = "64")]
#[test]
fn clones_keep_the_time_a_timer_has_left() {
    let (mut rt, clock) = runtime::<script_engine_nova::NovaEngine>();
    clock.skip(30.0);
    rt.eval("var log = []; setTimeout(function() { log.push('done'); }, 100);")
        .unwrap();
    clock.skip(5_000.0);
    let mut page = rt.snapshot_clone().expect("clone");
    assert_eq!(page.next_timer_delay().unwrap(), Some(100.0));
    assert_eq!(turn(&mut page), 0);
    clock.skip(100.0);
    assert_eq!(turn(&mut page), 1);
    assert_eq!(read(&mut page, "log.join()"), "done");
}

fn handlers_take_arguments_or_source<E: ScriptEngine>() {
    let (mut rt, clock) = runtime::<E>();
    rt.eval(
        "var log = [];
         setTimeout(function() {
           log.push(Array.from(arguments).join('+') + (this === window));
         }, 0, 'a', 2);
         setTimeout(\"log.push('source'); var declared = 1;\", 0);
         setTimeout({ toString: function() { log.push('text'); return \"log.push('object')\"; } }, 0);
         setTimeout('(', 0);
         var turns = 0;
         var interval = setInterval(function(step) {
           log.push(turns += step);
           if (turns === 6) clearInterval(String(interval));
         }, 1, 3);
         log.push([setTimeout, setInterval, clearTimeout, clearInterval].map(
           function(timer) { return timer.name + timer.length; }).join('/'));
         try { setTimeout(); } catch (error) { log.push(error.name); }
         try { setTimeout(Symbol()); } catch (error) { log.push(error.name); }",
    )
    .unwrap();
    drain(&mut rt, &clock);
    assert_eq!(
        read(&mut rt, "log.join() + '|' + declared"),
        "text,setTimeout1/setInterval1/clearTimeout0/clearInterval0,TypeError,TypeError,\
         a+2true,source,object,3,6|1"
    );
}

fn delays_are_long_integers<E: ScriptEngine>() {
    let (mut rt, _) = runtime::<E>();
    for (delay, expected) in [
        ("Math.pow(2, 32)", 0.0),
        ("Math.pow(2, 32) + 7.9", 7.0),
        ("-100", 0.0),
        ("'12'", 12.0),
        ("undefined", 0.0),
        ("NaN", 0.0),
    ] {
        rt.eval(&format!("var id = setTimeout(function() {{}}, {delay});"))
            .unwrap();
        assert_eq!(rt.next_timer_delay().unwrap(), Some(expected), "{delay}");
        rt.eval("clearTimeout(id)").unwrap();
        assert_eq!(rt.next_timer_delay().unwrap(), None);
    }
}

fn deep_nesting_waits_four_milliseconds<E: ScriptEngine>() {
    let (mut rt, clock) = runtime::<E>();
    rt.eval(
        "var times = [];
         (function again() {
           times.push(performance.now());
           if (times.length < 10) setTimeout(again, 0);
         })();",
    )
    .unwrap();
    drain(&mut rt, &clock);
    assert_eq!(read(&mut rt, "times.join()"), "0,0,0,0,0,0,0,4,8,12");

    let (mut rt, clock) = runtime::<E>();
    rt.eval(
        "var times = [];
         var interval = setInterval(function() {
           times.push(performance.now());
           if (times.length === 9) clearInterval(interval);
         }, 0);",
    )
    .unwrap();
    drain(&mut rt, &clock);
    assert_eq!(read(&mut rt, "times.join()"), "0,0,0,0,0,0,4,8,12");

    let (mut rt, clock) = runtime::<E>();
    rt.eval(
        "var waits = [];
         function wait(label) {
           var start = performance.now();
           setTimeout(function() { waits.push(label + (performance.now() - start)); }, 0);
         }
         (function again(depth) {
           if (depth < 8) return setTimeout(again, 0, depth + 1);
           wait('timer');
           Promise.resolve().then(function() { wait('microtask'); });
         })(0);",
    )
    .unwrap();
    drain(&mut rt, &clock);
    assert_eq!(read(&mut rt, "waits.join()"), "microtask0,timer4");
}

fn frame_times_follow_each_realm<E: ScriptEngine>() {
    let (mut rt, clock) = runtime::<E>();
    clock.skip(100.0);
    let child = rt
        .create_child_realm(HostState::default())
        .expect("child realm");
    let times = rt.eval("globalThis.times = []; times").unwrap();
    rt.engine_mut()
        .set_global_in_realm(child, "times", &times)
        .unwrap();
    let ask =
        "requestAnimationFrame(function(now) { times.push(now + '/' + performance.now()); });";
    rt.eval(ask).unwrap();
    rt.eval_in_realm(child, ask).unwrap();
    clock.skip(16.0);
    let now = rt.clock_elapsed_ms();
    assert_eq!(rt.run_animation_frame_callbacks(now).unwrap(), 2);
    assert_eq!(read(&mut rt, "times.join()"), "116/116,16/16");
}

fn held_frames_count_from_each_realms_creation<E: ScriptEngine>() {
    let (mut rt, clock) = runtime::<E>();
    rt.hold_timers();
    rt.run_timers(1, 100.0).unwrap();
    clock.skip(5_000.0);
    let child = rt
        .create_child_realm(HostState::default())
        .expect("child realm");
    let times = rt.eval("globalThis.times = []; times").unwrap();
    rt.engine_mut()
        .set_global_in_realm(child, "times", &times)
        .unwrap();
    let ask = "requestAnimationFrame(function(now) { times.push(now); });";
    rt.eval(ask).unwrap();
    rt.eval_in_realm(child, ask).unwrap();
    clock.skip(3_000.0);
    assert_eq!(rt.run_animation_frame_callbacks(116.0).unwrap(), 2);
    assert_eq!(read(&mut rt, "times.join()"), "116,16");
}

fn messages_are_not_timers<E: ScriptEngine>() {
    let (mut rt, clock) = runtime::<E>();
    rt.eval(
        "var log = [], channel = new MessageChannel(), hops = 0;
         channel.port2.onmessage = function() {
           log.push(performance.now());
           if (++hops < 12) channel.port1.postMessage(hops);
         };
         addEventListener('message', function(event) {
           log.push(event.data + performance.now());
         });
         globalThis.setTimeout = function() {};
         channel.port1.postMessage(0);
         postMessage('window', '*');",
    )
    .unwrap();
    drain(&mut rt, &clock);
    assert_eq!(
        read(&mut rt, "log.join()"),
        "0,window0,0,0,0,0,0,0,0,0,0,0,0"
    );
}

fn pages_cannot_reach_the_timer_clock<E: ScriptEngine>() {
    let (mut rt, clock) = runtime::<E>();
    let child = rt
        .create_child_realm(HostState::default())
        .expect("child realm");
    let names = "['__timerTime', '__hrNow', '__hrMoment', '__hrEpoch', '__hrAt', '__queueTask',
      '__cancelTask', '__queueFrameStep', '__loadFrameDocument', '__runNavigations',
      '__decode_utf8', '__write_utf8'].filter(function(name) { return name in globalThis; }).join()";
    assert_eq!(read(&mut rt, names), "");
    let seen = rt.eval_in_realm(child, names).expect("child names");
    assert_eq!(rt.value_to_string(&seen).unwrap(), "");
    rt.eval("var fired = 0; setTimeout(function() { fired++; }, 10);")
        .unwrap();
    for bad in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        assert_eq!(rt.run_timers(1, bad).unwrap(), 0);
        assert_eq!(rt.next_timer_delay().unwrap(), Some(10.0));
    }
    clock.skip(10.0);
    assert_eq!(turn(&mut rt), 1);
}

macro_rules! per_backend {
    ($($name:ident, $boa:ident, $nova:ident;)*) => {$(
        #[test]
        fn $boa() {
            $name::<script_engine_boa::BoaEngine>();
        }
        #[cfg(target_pointer_width = "64")]
        #[test]
        fn $nova() {
            $name::<script_engine_nova::NovaEngine>();
        }
    )*};
}

per_backend! {
    delays_count_from_the_call, delays_count_from_the_call_on_boa, delays_count_from_the_call_on_nova;
    held_timers_move_only_with_the_host, held_timers_move_only_with_the_host_on_boa, held_timers_move_only_with_the_host_on_nova;
    handlers_take_arguments_or_source, handlers_take_arguments_or_source_on_boa, handlers_take_arguments_or_source_on_nova;
    delays_are_long_integers, delays_are_long_integers_on_boa, delays_are_long_integers_on_nova;
    deep_nesting_waits_four_milliseconds, deep_nesting_waits_four_milliseconds_on_boa, deep_nesting_waits_four_milliseconds_on_nova;
    frame_times_follow_each_realm, frame_times_follow_each_realm_on_boa, frame_times_follow_each_realm_on_nova;
    held_frames_count_from_each_realms_creation, held_frames_count_from_each_realms_creation_on_boa, held_frames_count_from_each_realms_creation_on_nova;
    messages_are_not_timers, messages_are_not_timers_on_boa, messages_are_not_timers_on_nova;
    pages_cannot_reach_the_timer_clock, pages_cannot_reach_the_timer_clock_on_boa, pages_cannot_reach_the_timer_clock_on_nova;
}
