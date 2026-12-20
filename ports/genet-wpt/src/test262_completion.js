(function () {
  const harnessDone = globalThis.$DONE;
  if (typeof harnessDone !== 'function') {
    throw new TypeError('Test262 async harness did not install $DONE');
  }
  const apply = Reflect.apply;
  let calls = 0;
  let failed = false;
  globalThis.$DONE = function (error) {
    const result = apply(harnessDone, this, arguments);
    calls += 1;
    if (error) failed = true;
    return result;
  };
  return function () {
    return calls === 1 ? (failed ? 2 : 1) : 0;
  };
})()
