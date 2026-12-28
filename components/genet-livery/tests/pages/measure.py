import argparse
import base64
import html
import json
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
FONT = HERE.parents[3] / "tests/fixtures/wpt/tests/fonts/Ahem.ttf"
BROWSERS = [
    "msedge",
    "google-chrome",
    "chromium",
    "chromium-browser",
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
]
FLAGS = [
    "--headless=new",
    "--disable-gpu",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-sync",
    "--disable-extensions",
    "--disable-background-networking",
    "--disable-component-update",
    "--window-size=800,600",
    "--force-device-scale-factor=1",
    "--timeout=60000",
    "--virtual-time-budget=60000",
    "--dump-dom",
]
DRIVER = r"""<!DOCTYPE html><meta charset=utf-8><body>
<script id=data type=application/json>PAGES</script><script>
const pages = JSON.parse(document.getElementById('data').textContent);
const round = value => Math.round(value * 1000) / 1000;
const rect = box => [box.x, box.y, box.width, box.height].map(round);
function runsOf(document, node) {
  const runs = [];
  for (let index = 0; index < node.data.length; index++) {
    if (/\s/.test(node.data[index])) continue;
    const range = document.createRange();
    range.setStart(node, index);
    range.setEnd(node, index + 1);
    const box = range.getClientRects()[0];
    if (!box || !box.width) continue;
    const last = runs[runs.length - 1];
    if (last && Math.abs(last[1] - box.y) < 0.1 && Math.abs(last[0] + last[2] - box.x) < 0.1)
      last[2] = round(last[2] + box.width);
    else runs.push(rect(box));
  }
  return runs;
}
async function measure(page) {
  const frame = document.createElement('iframe');
  frame.style.cssText = 'width:800px;height:600px;border:0;position:absolute;left:0;top:0';
  document.body.append(frame);
  const inner = frame.contentDocument;
  inner.open();
  inner.write(page.html);
  inner.close();
  await inner.fonts.load('10px a');
  await inner.fonts.ready;
  const boxes = page.ids.map(id => {
    const element = id === 'html' || id === 'body'
      ? inner.querySelector(id) : inner.querySelector('.' + id);
    const shown = element && element.getClientRects().length;
    return shown ? rect(element.getBoundingClientRect()) : null;
  });
  const texts = [];
  const nodes = inner.createTreeWalker(inner.body, NodeFilter.SHOW_TEXT);
  while (nodes.nextNode()) texts.push(runsOf(inner, nodes.currentNode));
  frame.remove();
  return {boxes, texts};
}
(async () => {
  const out = [];
  for (const page of pages) out.push(await measure(page));
  const result = document.createElement('pre');
  result.id = 'out';
  result.textContent = JSON.stringify(out);
  document.body.replaceChildren(result);
})();
</script>"""


def parts(path):
    head, *pages = re.split(r"(?m)^== ", path.read_text(encoding="utf-8"))
    css = head.replace("css:", "", 1).strip()
    for page in pages:
        name, rest = page.split("\n", 1)
        lines = rest.split("\n")
        marks = []
        while lines and lines[0].startswith("."):
            marks.append(lines.pop(0))
        yield css, name.strip(), marks, "\n".join(lines).strip()


def value(marks, key):
    prefix = f".{key} "
    return [mark[len(prefix) :] for mark in marks if mark.startswith(prefix)]


def ids(marks):
    return [box.split(" ", 1)[0] for box in value(marks, "box")]


def document(css, marks, body, face):
    doctype = "" if ".quirks" in marks else "<!DOCTYPE html>"
    style = " ".join([face, css, *value(marks, "css")])
    if "url(squares.ttf)" in style:
        font = base64.b64encode((HERE / "squares.ttf").read_bytes()).decode()
        style = style.replace("url(squares.ttf)", f"url(data:font/ttf;base64,{font})")
    return (
        f"{doctype}<html><head><style>{style}</style></head><body>{body}</body></html>"
    )


def ask(browser, pages):
    data = json.dumps(pages).replace("</", "<\\/")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as work:
        driver = Path(work, "pages.html")
        driver.write_text(DRIVER.replace("PAGES", data), encoding="utf-8")
        profile = f"--user-data-dir={Path(work, 'profile')}"
        command = [browser, *FLAGS, profile, driver.as_uri()]
        shown = subprocess.run(command, capture_output=True, timeout=120)
    found = re.search(
        r'<pre id="out">(.*?)</pre>', shown.stdout.decode("utf-8", "replace"), re.S
    )
    if not found:
        sys.exit("the browser gave no result:\n" + shown.stderr.decode("utf-8", "replace"))
    return json.loads(html.unescape(found.group(1)))


def written(rect):
    return "none" if rect is None else " ".join(f"{number:g}" for number in rect)


def measured(path, browser, face):
    pages = list(parts(path))
    answers = ask(
        browser,
        [
            {"ids": ids(marks), "html": document(css, marks, body, face)}
            for css, _, marks, body in pages
        ],
    )
    out = [f"css: {pages[0][0]}"]
    for (_, name, marks, body), answer in zip(pages, answers):
        out.append(f"== {name}")
        out += [mark for mark in marks if not mark.startswith((".box ", ".text"))]
        out += [
            f".box {id} {written(rect)}" for id, rect in zip(ids(marks), answer["boxes"])
        ]
        texts = answer["texts"]
        while texts and not texts[-1]:
            texts.pop()
        out += [
            " ".join([".text", " | ".join(written(run) for run in runs)]).rstrip()
            for runs in texts
        ]
        out.append(body)
    return "\n".join(out) + "\n"


def main():
    options = argparse.ArgumentParser()
    options.add_argument("files", nargs="+", type=Path)
    options.add_argument("--browser")
    options = options.parse_args()
    names = [options.browser] if options.browser else BROWSERS
    browser = next(filter(None, map(shutil.which, names)), None)
    if browser is None:
        sys.exit("no Chromium found; name one with --browser")
    font = base64.b64encode(FONT.read_bytes()).decode()
    face = f"@font-face {{ font-family: a; src: url(data:font/ttf;base64,{font}) }}"
    for path in options.files:
        path.write_text(measured(path, browser, face), encoding="utf-8", newline="\n")
        print(path.name)


if __name__ == "__main__":
    main()
