self.onmessage = function () {
  fetch("/worker-gate?case=worker")
    .then(function (response) { return response.text(); })
    .then(function (text) {
      if (text !== "WORKER_GATE_OK") throw new Error("unexpected worker gate body");
      postMessage("WORKER_OK");
    });
};
