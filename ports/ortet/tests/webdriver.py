"""Run Ortet's native WebDriver acceptance test: python webdriver.py PATH_TO_ORTET bole|vano.

Requires a native display. Uses a private HTTP fixture, a loopback driver port chosen
by the OS, the actual scripted document, native input routing, and presented PNGs.
"""
# SPDX-License-Identifier: MPL-2.0
import argparse
import base64
import http.server
import json
import pathlib
import re
import struct
import subprocess
import tempfile
import threading
import time
import urllib.error
import urllib.request


PAGE = b"""<!doctype html><title>Driver fixture</title>
<style>*{margin:0}html{background:#123456}body{height:100vh}button{width:96px;height:55px}</style>
<button id="go">Switch</button><script>
window.initialViewport=[innerWidth,innerHeight,outerWidth,outerHeight,devicePixelRatio];window.clicks=0;document.querySelector('#go').addEventListener('click',()=>{
window.clicks++;document.body.style.backgroundColor='#f12435'});
</script>"""


class Document(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(PAGE)))
        self.end_headers()
        self.wfile.write(PAGE)

    def log_message(self, *args):
        pass


class Client:
    def __init__(self, port):
        self.url = f"http://127.0.0.1:{port}"
        self.session = ""

    def request(self, method, path, body=None, expected_error=None):
        print(method, path, flush=True)
        data = json.dumps(body).encode() if body is not None else None
        request = urllib.request.Request(
            self.url + path, data, {"Content-Type": "application/json"}, method=method
        )
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                value = json.load(response)["value"]
        except urllib.error.HTTPError as exc:
            error = json.load(exc)["value"]
            if error["error"] != expected_error:
                raise AssertionError(error) from exc
            return
        assert expected_error is None, (expected_error, value)
        return value

    def command(self, method, path, body=None, **kwargs):
        return self.request(method, "/session/" + self.session + path, body, **kwargs)

    def script(self, source, args=(), asynchronous=False, **kwargs):
        return self.command(
            "POST", "/execute/" + ("async" if asynchronous else "sync"),
            {"script": source, "args": list(args)}, **kwargs
        )

    def pixels(self):
        data = base64.b64decode(self.command("GET", "/screenshot"), validate=True)
        assert data.startswith(b"\x89PNG\r\n\x1a\n")
        return data, struct.unpack(">II", data[16:24])


def exercise(client, url):
    assert client.request("GET", "/status")["ready"]
    client.request("POST", "/session", {"capabilities": {"alwaysMatch": {
        "acceptInsecureCerts": True
    }}}, expected_error="session not created")
    session = client.request("POST", "/session", {"capabilities": {"alwaysMatch": {
        "browserName": "genet", "timeouts": {"script": 3000}
    }}})
    client.session = session["sessionId"]
    assert session["capabilities"]["acceptInsecureCerts"] is False
    assert not client.request("GET", "/status")["ready"]

    first = client.command("GET", "/window")
    initial = client.script("return window.initialViewport")
    initial_rect = client.command("GET", "/window/rect")
    assert initial[2:4] == [initial_rect["width"], initial_rect["height"]], (initial, initial_rect)
    client.script("window.beforeSwitch = 91;")
    second = client.command("POST", "/window/new", {"type": "tab"})["handle"]
    client.command("POST", "/window", {"handle": second})
    assert client.script("return typeof window.beforeSwitch") == "undefined"
    assert client.script("return arguments[0]+arguments[1]", [8, 11]) == 19
    assert client.script("arguments[0](document.readyState)", asynchronous=True) == "complete"

    client.command("POST", "/url", {"url": url})
    assert client.command("GET", "/title") == "Driver fixture"
    assert client.script("const done=arguments[0]; requestAnimationFrame(()=>"
                         "requestAnimationFrame(()=>done(42)));", asynchronous=True) == 42
    el = client.script("return document.querySelector('#go')")
    assert client.script("return arguments[0].id", [el]) == "go"
    element_id = el["element-6066-11e4-a52e-4f735466cecf"]
    # WPT sizes the outer window from its measured chrome to obtain a CSS viewport.
    geometry = client.script("return [innerWidth, innerHeight, outerWidth, outerHeight, devicePixelRatio]")
    assert client.script("return window.initialViewport") == geometry
    rect = client.command("GET", "/window/rect")
    assert geometry[2:4] == [rect["width"], rect["height"]], (geometry, rect)
    print("Native CSS viewport, outer size, device pixel ratio:", geometry, flush=True)
    chrome = client.script("return [window.outerWidth - window.innerWidth, window.outerHeight - window.innerHeight]")
    target = {"width": 400 + chrome[0], "height": 280 + chrome[1]}
    applied = client.command("POST", "/window/rect", target)
    assert (applied["width"], applied["height"]) == (target["width"], target["height"]), applied
    assert client.script("return [innerWidth,innerHeight]") == [400,280]
    before, size = client.pixels()
    client.command("POST", f"/element/{element_id}/click", {})
    assert client.script("return window.clicks") == 1
    after, after_size = client.pixels()
    assert size == after_size and before != after
    assert size == (round(400 * geometry[4]), round(280 * geometry[4])), (size, geometry)

    client.command("POST", "/actions", {"actions": [{"type": "pointer", "id": "mouse",
        "parameters": {"pointerType": "mouse"}, "actions": [
            {"type": "pointerMove", "x": 10, "y": 10, "duration": 20},
            {"type": "pointerDown", "button": 0}, {"type": "pointerUp", "button": 0}
        ]}]})
    client.command("DELETE", "/actions")
    assert client.script("return window.clicks") == 2
    client.command("POST", "/timeouts", {"implicit": 1200})
    client.script("setTimeout(() => {const n=document.createElement('div'); n.id='late';"
                  " document.body.appendChild(n)}, 150)")
    late = client.command("POST", "/element", {"using": "css selector", "value": "#late"})
    assert client.script("return arguments[0].id", [late]) == "late"
    client.command("POST", "/timeouts", {"script": 80, "implicit": 0})
    client.script("void 0;", asynchronous=True, expected_error="script timeout")
    client.command("POST", "/url", {"url": url})
    client.script("return arguments[0].id", [el], expected_error="stale element reference")
    client.command("POST", "/window", {"handle": "missing"}, expected_error="no such window")
    assert client.command("DELETE", "/window") == [first]
    client.command("POST", "/window", {"handle": first})
    assert client.script("return beforeSwitch") == 91
    client.command("DELETE", "")
    assert client.request("GET", "/status")["ready"]
    client.session = client.request("POST", "/session", {"capabilities": {}})["sessionId"]
    assert client.script("return typeof window.beforeSwitch") == "undefined"
    # Leave the session open for process shutdown, as an interrupted client can.



def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=pathlib.Path)
    parser.add_argument("engine", choices=["bole", "vano"])
    args = parser.parse_args()
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Document) as server:
        url = f"http://127.0.0.1:{server.server_port}/"
        threading.Thread(target=server.serve_forever, daemon=True).start()
        with tempfile.TemporaryDirectory() as directory:
            logfile = pathlib.Path(directory) / "ortet.log"
            with logfile.open("wb") as output:
                child = subprocess.Popen([args.binary.resolve(), "--webdriver", "0", "--engine",
                    args.engine, "--size", "320x200", "--url", url], stdout=output, stderr=output)
                try:
                    deadline = time.monotonic() + 60
                    while time.monotonic() < deadline and child.poll() is None:
                        log = logfile.read_text(encoding="utf8", errors="replace")
                        bind = re.search(r"WebDriver listening on 127\.0\.0\.1:(\d+)", log)
                        if bind:
                            break
                        time.sleep(.1)
                    else:
                        raise RuntimeError(logfile.read_text(errors="replace"))
                    exercise(Client(bind.group(1)), url)
                finally:
                    child.terminate()
                    try:
                        child.wait(timeout=10)
                    except subprocess.TimeoutExpired:
                        child.kill()
                        child.wait()
                        raise RuntimeError("driver did not exit after termination")
                    server.shutdown()


if __name__ == "__main__":
    main()
