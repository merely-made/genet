const canvas = document.getElementById("surface");
const state = document.getElementById("state");

function fail(message) {
  state.textContent = "Ortet WebGL receipt failed: " + message;
}

function run() {
  if (document.body.dataset.inlineReady !== "yes") {
    fail("inline DOM ordering");
    return;
  }
  if (!canvas || !state || typeof canvas.getContext !== "function") {
    fail("canvas missing");
    return;
  }

  const gl = canvas.getContext("webgl");
  if (!gl) {
    fail("WebGL context missing");
    return;
  }
  if (gl !== canvas.getContext("webgl")) {
    fail("context identity changed");
    return;
  }
  if (gl.drawingBufferWidth !== 320 || gl.drawingBufferHeight !== 200) {
    fail("initial drawing buffer size");
    return;
  }

  gl.clearColor(0.77, 0.24, 0.24, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  if (gl.getError() !== gl.NO_ERROR) {
    fail("initial clear error");
    return;
  }

  canvas.width = 160;
  canvas.height = 100;
  if (gl !== canvas.getContext("webgl") ||
      gl.drawingBufferWidth !== 160 || gl.drawingBufferHeight !== 100) {
    fail("resize changed context identity or dimensions");
    return;
  }

  gl.clearColor(0.184, 0.42, 0.235, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  if (gl.getError() !== gl.NO_ERROR) {
    fail("resized clear error");
    return;
  }

  state.textContent = "Ortet WebGL receipt complete";
  document.documentElement.dataset.webglComplete = "yes";
}

run();
