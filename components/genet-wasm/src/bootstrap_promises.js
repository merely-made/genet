
  const SuspendError = errorClass('SuspendError');

  class Suspending {
    constructor(fn) {
      if (typeof fn !== 'function') throw new TypeError('WebAssembly.Suspending takes a function');
      state.suspending.set(adopt(this, new.target, 'Suspending'), fn);
    }
  }
  const mayPause = () => {
    if (!N.Pausable()) {
      throw new SuspendError('only a call made through WebAssembly.promising can wait for a promise');
    }
  };
  const pauseFor = (value, results) => {
    state.awaited = { value, results };
    N.Pause();
  };

  const PAUSE = 'paused:';
  const pausedCall = (text, group) => {
    if (!text.startsWith(PAUSE)) throw stopped(text, group);
    const held = { kind: PAUSED, handle: Number(text.slice(PAUSE.length)), done: false };
    const { value, results } = state.awaited;
    state.awaited = null;
    const call = { held, value, results };
    N.Retain(PAUSED, held.handle);
    watch(call, held);
    return call;
  };
  const dropPaused = ({ held }) => {
    held.done = true;
    release(PAUSED, held.handle);
  };
  const finished = async (wasmFunc, args) => {
    const handle = functions.handle(wasmFunc);
    const group = groups.get(wasmFunc);
    const { params, results, all, crosses } = shape(parse(N.Signature(handle)));
    if (!crosses) crossing(all);
    const values = lowerAll(params, args, group);
    let r;
    try {
      r = N.Start(TRAPPED, group.call, handle, ...values);
    } finally {
      sync();
    }
    while (r === TRAPPED) {
      const call = pausedCall(N.Stopped(), group);
      try {
        let answer = [];
        try {
          answer = answered(call.results, await call.value, group);
        } catch (error) {
          raise(error, group);
        }
        r = N.Resume(TRAPPED, group.call, call.held.handle, ...answer);
      } finally {
        dropPaused(call);
        sync();
      }
    }
    return received(results, r, group);
  };
  const promising = (wasmFunc) => {
    functions.handle(wasmFunc);
    const run = (...args) => finished(wasmFunc, args);
    defineProperty(run, 'name', { value: '', configurable: true });
    defineProperty(run, 'length', { value: 1, configurable: true });
    return run;
  };
