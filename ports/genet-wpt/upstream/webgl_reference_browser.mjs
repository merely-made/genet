// SPDX-License-Identifier: MPL-2.0

// Isolated headed browser sessions for the local conformance fixture.
// Chromium uses its DevTools socket; Firefox uses the native BiDi endpoint.
import { spawn } from "node:child_process";
import { mkdtemp, realpath, rm } from "node:fs/promises";
import { dirname, join } from "node:path";
import { setTimeout as pause } from "node:timers/promises";

export class BrowserUnavailable extends Error {
    constructor(outcome, message) {
        super(message);
        this.outcome = outcome;
    }
}

async function openProtocol(endpoint) {
    const socket = new WebSocket(endpoint);
    const waiting = new Map();
    let next = 1;
    await new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
            socket.close();
            reject(new Error("browser protocol connection timed out"));
        }, 10000);
        socket.addEventListener("open", () => {
            clearTimeout(timer);
            resolve();
        }, { once: true });
        socket.addEventListener("error", () => {
            clearTimeout(timer);
            reject(new Error("cannot open the browser protocol connection"));
        }, { once: true });
    });
    socket.addEventListener("message", (event) => {
        const reply = JSON.parse(event.data);
        waiting.get(reply.id)?.finish(reply);
    });
    socket.addEventListener("close", () => {
        for (const { finish } of waiting.values()) {
            finish({ unavailable: true });
        }
    });
    return {
        call(method, params, timeout = 15000, routing = {}) {
            const id = next++;
            return new Promise((resolve, reject) => {
                const timer = setTimeout(() => {
                    waiting.delete(id);
                    reject(new BrowserUnavailable("browser-timeout", `${method} timed out`));
                }, timeout);
                waiting.set(id, {
                    finish(reply) {
                        clearTimeout(timer);
                        waiting.delete(id);
                        if (reply.unavailable) {
                            reject(new BrowserUnavailable("browser-disconnected", `${method}: browser connection closed`));
                        } else if (reply.error) {
                            reject(new Error(`${method}: ${JSON.stringify(reply.error)} ${reply.message ?? ""}`));
                        } else {
                            resolve(reply.result);
                        }
                    },
                });
                if (socket.readyState === WebSocket.OPEN) {
                    socket.send(JSON.stringify({ id, method, params, ...routing }));
                } else {
                    waiting.get(id).finish({ unavailable: true });
                }
            });
        },
        close() { socket.close(); },
    };
}

async function launchProcess(kind, executable, output, inspectGpu) {
    const parent = await realpath(output);
    const profile = await mkdtemp(join(parent, ".reference-profile-"));
    const launchArgs = kind === "chromium" ? [
        `--user-data-dir=${profile}`,
        "--remote-debugging-address=127.0.0.1",
        "--remote-debugging-port=0",
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-background-networking",
        "about:blank",
    ] : [
        "-no-remote",
        "-profile", profile,
        "--remote-debugging-port", "0",
        "about:blank",
    ];
    const env = { ...process.env };
    delete env.MOZ_HEADLESS;
    delete env.MOZ_REMOTE_ALLOW_SYSTEM_ACCESS;
    if (inspectGpu) env.MOZ_REMOTE_ALLOW_SYSTEM_ACCESS = "1";
    const browser = spawn(executable, launchArgs, { env, stdio: ["ignore", "ignore", "pipe"] });
    let diagnostics = "";
    let startupError;
    browser.on("error", error => { startupError = error; });
    browser.stderr.setEncoding("utf8");
    browser.stderr.on("data", chunk => {
        diagnostics = (diagnostics + chunk).slice(-4096);
    });

    async function stop() {
        const isRunning = () => !startupError && browser.exitCode === null && browser.signalCode === null;
        for (let tries = 0; tries < 15 && isRunning(); ++tries) await pause(100);
        if (isRunning()) {
            browser.kill();
            for (let tries = 0; tries < 30 && isRunning(); ++tries) await pause(100);
        }
        if (isRunning()) throw new Error("browser still owns its profile: " + profile);
        const resolved = await realpath(profile);
        if (dirname(resolved) !== parent) {
            throw new Error("refusing to remove a profile outside the census output directory");
        }
        await rm(resolved, { recursive: true, force: true, maxRetries: 8, retryDelay: 300 });
    }

    try {
        const deadline = Date.now() + 30000;
        const announcement = kind === "chromium"
            ? /DevTools listening on (ws:\/\/127\.0\.0\.1:\d+\/devtools\/browser\/[^\s]+)/
            : /WebDriver BiDi listening on (ws:\/\/127\.0\.0\.1:\d+)/;
        while (Date.now() < deadline) {
            if (startupError) throw startupError;
            if (browser.exitCode !== null || browser.signalCode !== null) break;
            const match = diagnostics.match(announcement);
            if (match) return { endpoint: match[1], stop };
            await pause(100);
        }
        throw new Error(`${kind} did not open its local protocol endpoint: ${diagnostics}`);
    } catch (error) {
        await stop();
        throw error;
    }
}

async function chromium(protocol, parentUrl) {
    const { product } = await protocol.call("Browser.getVersion", {});
    const systemInfo = await protocol.call("SystemInfo.getInfo", {});
    const { targetId } = await protocol.call("Target.createTarget", { url: "about:blank" });
    const { sessionId } = await protocol.call("Target.attachToTarget", { targetId, flatten: true });
    function pageCall(method, params, timeout) {
        return protocol.call(method, params, timeout, { sessionId });
    }
    await pageCall("Page.enable", {});
    const nav = await pageCall("Page.navigate", { url: parentUrl });
    if (nav.errorText) throw new Error(nav.errorText);
    return {
        version: product,
        devices: systemInfo.gpu.devices,
        async evaluate(expression, timeout) {
            const value = await pageCall("Runtime.evaluate", {
                expression, returnByValue: true, awaitPromise: true,
            }, timeout);
            if (value.exceptionDetails) throw new Error(JSON.stringify(value.exceptionDetails));
            return value.result.value;
        },
        async close() {
            await protocol.call("Browser.close", {}, 5000);
        },
    };
}

async function firefox(protocol, parentUrl) {
    const session = await protocol.call("session.new", { capabilities: {} });
    const { context } = await protocol.call("browsingContext.create", { type: "tab" });
    await protocol.call("browsingContext.navigate", { context, url: parentUrl, wait: "complete" });
    return {
        version: session.capabilities.browserVersion,
        async evaluate(expression, timeout) {
            const value = await protocol.call("script.evaluate", {
                expression, target: { context }, awaitPromise: true,
            }, timeout);
            if (value.type !== "success") throw new Error(JSON.stringify(value.exceptionDetails));
            return value.result.value;
        },
        async close() {
            await protocol.call("browser.close", {}, 5000);
        },
    };
}

export async function launchReference(kind, executable, parentUrl, output, { inspectGpu = false } = {}) {
    const { endpoint, stop } = await launchProcess(kind, executable, output, inspectGpu);
    let protocol;
    try {
        protocol = await openProtocol(kind === "chromium" ? endpoint : endpoint + "/session");
        const browser = await (kind === "chromium" ? chromium : firefox)(protocol, parentUrl);
        return {
            ...browser,
            async close() {
                try {
                    await browser.close();
                } catch (error) {
                    // A normal browser exit can close the transport before replying.
                    console.error(error.message);
                } finally {
                    protocol.close();
                    await stop();
                }
            },
        };
    } catch (error) {
        protocol?.close();
        await stop();
        throw error;
    }
}
