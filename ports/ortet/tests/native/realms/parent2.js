if (document.body.dataset.inlineReady !== "yes") {
  throw new Error("the inline setup did not precede the external script");
}
document.getElementById("state").firstChild.data = "Ortet G5 realms sequence complete";
document.documentElement.className = "complete";
