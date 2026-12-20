import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { basename, join } from "node:path";

const values = new Map();
for (let index = 2; index < process.argv.length; index += 2) {
  values.set(process.argv[index], process.argv[index + 1]);
}
const artifact = values.get("--artifact");
const port = Number(values.get("--port"));
if (!artifact || !Number.isInteger(port)) throw new Error("usage: --artifact DIR --port PORT");

const fixtureRoot = join(process.cwd(), "ports", "ortet", "tests", "native", "realms");
const types = new Map([
  [".html", "text/html; charset=utf-8"],
  [".js", "text/javascript; charset=utf-8"],
  [".css", "text/css; charset=utf-8"],
]);
const served = [];

function record(path) {
  served.push({ sequence: served.length + 1, path });
  writeFileSync(join(artifact, "server-requests.json"), JSON.stringify(served, null, 2));
}

const server = createServer((request, response) => {
  const url = new URL(request.url, `http://127.0.0.1:${port}`);
  const name = basename(url.pathname);
  const extension = name.slice(name.lastIndexOf("."));
  const file = join(fixtureRoot, name);
  if (!types.has(extension) || !existsSync(file)) {
    record(`${url.pathname} 404`);
    response.writeHead(404, { "content-type": "text/plain; charset=utf-8", "cache-control": "no-store" });
    response.end("not a fixture");
    return;
  }
  record(url.pathname);
  response.writeHead(200, { "content-type": types.get(extension), "cache-control": "no-store" });
  response.end(readFileSync(file));
});

server.listen(port, "127.0.0.1");
