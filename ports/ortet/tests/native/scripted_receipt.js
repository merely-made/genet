const activate = document.getElementById("activate");
const state = document.getElementById("state");
activate.addEventListener("click", function () {
  if (document.body.dataset.inlineReady !== "yes") {
    state.textContent = "Ortet O5 native receipt inline failure";
    return;
  }
  setTimeout(function () {
    Promise.resolve().then(function () {
      document.documentElement.className = "complete";
      state.textContent = "Ortet O5 native receipt complete";
    });
  }, 0);
});
