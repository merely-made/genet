const activate = document.getElementById("activate");
const state = document.getElementById("state");

activate.addEventListener("click", function () {
  if (document.body.dataset.inlineReady !== "yes") {
    state.textContent = "Ortet G5 arena sequence inline failure";
    return;
  }
  runSequence();
});

function runSequence() {
  let victim = document.getElementById("victim");
  let victimChild = document.getElementById("victim-child");
  if (!victim || !victimChild || victimChild.parentNode !== victim) {
    state.textContent = "Ortet G5 retain failed: node or descendant missing";
    return;
  }
  const retainedId = victim.id;

  setTimeout(function () {
    victim.remove();
    if (document.getElementById(retainedId)) {
      state.textContent = "Ortet G5 detach failed: node still findable in tree";
      return;
    }
    if (victim.parentNode !== null || victimChild.parentNode !== victim) {
      state.textContent = "Ortet G5 detach failed: retained descendant unreadable";
      return;
    }

    setTimeout(function () {
      if (victim.textContent !== "victim payloadchild") {
        state.textContent = "Ortet G5 collection-pressure failed: retained node did not survive";
        return;
      }

      const destination = document.getElementById("destination");
      destination.appendChild(victim);
      if (victim.parentNode !== destination || document.getElementById(retainedId) !== victim) {
        state.textContent = "Ortet G5 adopt failed: identity not preserved on reattachment";
        return;
      }

      victim.textContent = "victim reattached and mutated";
      victim.className = "reattached";

      setTimeout(function () {
        victim.remove();
        victim = null;
        victimChild = null;

        setTimeout(function () {
          document.documentElement.className = "complete";
          state.textContent = "Ortet G5 arena sequence complete";
        }, 240);
      }, 40);
    }, 40);
  }, 40);
}
