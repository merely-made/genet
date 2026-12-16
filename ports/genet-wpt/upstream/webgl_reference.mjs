// SPDX-License-Identifier: MPL-2.0

// Run the same manifest/served pages in installed, headed reference browsers.
// Example: node webgl_reference.mjs --browser chromium --executable <chrome>
//          --out <prepared census directory> --server-base <wpt serve origin>
import { readFile, realpath, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as pause } from "node:timers/promises";
import { parseArgs } from "node:util";
import { BrowserUnavailable, launchReference } from "./webgl_reference_browser.mjs";
import { appendJournal } from "./webgl_reference_journal.mjs";

const CASE_KEY = ({ profile, test }) => `${profile}: ${test}`;
const images = JSON.parse(await readFile(new URL(
    "../src/webgl_census/cross_origin_images.json", import.meta.url,
), "utf8"));
const fixturePolicy = "wpt-cross-origin-images-v1";

// Same Khronos imgUrl option and assets as the production-host runner.
function pageUrl(server, testCase) {
    const target = new URL("/webgl/" + testCase.test, server);
    target.searchParams.set("webglVersion", testCase.profile);
    target.searchParams.set("quiet", "1");
    const image = images[testCase.test];
    if (image && !["localhost", "127.0.0.1", "[::1]"].includes(server.hostname)) {
        const asset = new URL("/webgl/resources/" + image, server);
        asset.hostname = /(^|\.)not-web-platform\.test$/.test(server.hostname)
            ? "web-platform.test" : "not-web-platform.test";
        target.searchParams.set("imgUrl", asset.href);
    }
    return target;
}

function probeGpu() {
    const contexts = {};
    for (const name of ["webgl", "webgl2"]) {
        const gl = document.createElement("canvas").getContext(name);
        if (!gl) throw new Error(`${name} could not create a WebGL context`);
        const identity = gl.getExtension("WEBGL_debug_renderer_info");
        if (!identity) throw new Error(`${name} did not expose its actual GPU identity`);
        const gpu = {
            renderer: gl.getParameter(identity.UNMASKED_RENDERER_WEBGL),
            vendor: gl.getParameter(identity.UNMASKED_VENDOR_WEBGL),
        };
        if (!gpu.renderer || /swiftshader|llvmpipe|softpipe|software|warp|basic render/i.test(gpu.renderer)) {
            throw new Error(`${name} is not on a hardware GPU: ${gpu.renderer}`);
        }
        contexts[name] = gpu;
    }
    return { user_agent: navigator.userAgent, contexts };
}

// This is the parent entry contract used by the Khronos JS. WPT messages supply
// completion status and allow tests using only WPT's callbacks to be scored.
function runPage(href, deadline) {
    const frame = document.createElement("iframe");
    frame.width = 800;
    frame.height = 600;
    const target = new URL(href);
    const khronos = { pass: 0, fail: 0, skip: 0, failures: [], last_subtest: null };
    const wpt = { pass: 0, fail: 0, skip: 0, failures: [], last_subtest: null };
    let notified = false;
    let timer;
    let completionWait;
    return new Promise(resolve => {
        function result(channel, outcome, name, message) {
            channel[outcome]++;
            channel.last_subtest = {
                name: String(name ?? "").slice(0, 300),
                status: outcome,
                message: message == null ? null : String(message).slice(0, 300),
            };
            if (outcome === "fail" && channel.failures.length < 8) {
                channel.failures.push(channel.last_subtest);
            }
        }

        function finish(outcome, message) {
            clearTimeout(timer);
            clearTimeout(completionWait);
            window.removeEventListener("message", onMessage);
            delete window.webglTestHarness;
            frame.remove();
            const khronosReports = khronos.pass + khronos.fail + khronos.skip > 0;
            resolve(JSON.stringify({ outcome, message, ...(khronosReports ? khronos : wpt) }));
        }

        function onMessage(event) {
            if (event.source !== frame.contentWindow || event.origin !== target.origin) return;
            const data = event.data;
            if (data?.type === "result") {
                const subtest = data.test;
                if (subtest.name === "Overall test" && subtest.status === 0) return;
                result(wpt, subtest.status === 0 ? "pass" : "fail", subtest.name, subtest.message);
            } else if (data?.type === "complete") {
                const status = data.status;
                finish(status.status === 0 ? "ran" : "stopped", status.message ?? null);
            }
        }

        window.webglTestHarness = {
            reportResults(path, success, message, skipped) {
                if (path === target.pathname) {
                    result(khronos, skipped ? "skip" : success ? "pass" : "fail", message, null);
                }
            },
            notifyFinished(path) {
                if (path !== target.pathname || notified) return;
                notified = true;
                // First accept a WPT completion message if the test emits one.
                completionWait = setTimeout(() => finish("ran", null), 100);
            },
        };
        window.addEventListener("message", onMessage);
        timer = setTimeout(() => finish("timeout", "no completion before the page deadline"), deadline);
        frame.src = target.href;
        document.body.append(frame);
    });
}


async function firefoxGraphics(executable, out) {
    // Firefox buckets WebGL renderer strings for privacy. Use Firefox's own
    // diagnostic page in a separate local session; suite pages run without
    // privileged automation and without changing Firefox's privacy settings.
    const probe = await launchReference("firefox", executable, "about:support", out, { inspectGpu: true });
    try {
        const graphics = `JSON.stringify(Object.fromEntries(["webgl1", "webgl2"].map(profile => {
            const label = document.querySelector('[data-l10n-id="' + profile + '-renderer"]');
            return [profile, label?.parentElement.lastElementChild.textContent.trim()];
        })))`;
        for (let tries = 0; tries < 50; ++tries) {
            const actual = JSON.parse(await probe.evaluate(graphics));
            if (actual.webgl1 && actual.webgl2) {
                for (const value of Object.values(actual)) {
                    if (/swiftshader|llvmpipe|softpipe|software|warp|basic render/i.test(value)) {
                        throw new Error("Firefox diagnostics show software WebGL: " + value);
                    }
                }
                return actual;
            }
            await pause(100);
        }
        throw new Error("Firefox diagnostics did not expose its actual WebGL renderers");
    } finally {
        await probe.close();
    }
}

async function initialIdentity(browser) {
    for (let tries = 0; tries < 50; ++tries) {
        const ready = await browser.evaluate("location.pathname === '/common/blank.html' && !!document.body");
        if (ready) {
            return JSON.parse(await browser.evaluate(`JSON.stringify((${probeGpu.toString()})())`));
        }
        await pause(100);
    }
    throw new Error("did not load the same-origin WPT parent page");
}


async function readPrior(journal, metadata, selection) {
    let text;
    try {
        text = await readFile(journal, "utf8");
    } catch (error) {
        if (error.code === "ENOENT") return new Map();
        throw error;
    }
    // Check before touching a torn line or accepting a complete journal.
    const prior = JSON.parse(await readFile(metadata, "utf8"));
    if (Object.keys(selection).some(key => prior[key] !== selection[key])) {
        throw new Error(`${journal} describes a different browser run; choose another output`);
    }
    const results = new Map();
    for (const line of text.trimEnd().split("\n")) {
        try {
            const result = JSON.parse(line);
            results.set(CASE_KEY(result), result);
        } catch (error) {
            if (!(error instanceof SyntaxError)) throw error;
        }
    }
    if (!text.endsWith("\n")) await appendJournal(journal, "\n");
    return results;
}

async function writeRun(file, metadata) {
    const json = JSON.stringify(metadata, null, 2) + "\n";
    try {
        await writeFile(file, json, { flag: "wx" });
    } catch (error) {
        if (error.code !== "EEXIST") throw error;
        if (await readFile(file, "utf8") !== json) {
            throw new Error(`${file} describes a different browser run; choose another output`);
        }
    }
}

async function main() {
    const { values: args } = parseArgs({
        options: {
            browser: { type: "string" },
            executable: { type: "string" },
            out: { type: "string" },
            "server-base": { type: "string" },
            profile: { type: "string", default: "all" },
            match: { type: "string", default: "" },
            shard: { type: "string", default: "0" },
            shards: { type: "string", default: "1" },
            "deadline-ms": { type: "string", default: "90000" },
        },
    });
    if (!["chromium", "firefox"].includes(args.browser)) {
        throw new Error("--browser must be chromium or firefox");
    }
    if (!["all", "1", "2"].includes(args.profile)) throw new Error("invalid --profile");
    if (!args.executable || !args.out || !args["server-base"]) {
        throw new Error("--executable, --out and --server-base are required");
    }
    const shard = Number(args.shard);
    const shards = Number(args.shards);
    const deadline = Number(args["deadline-ms"]);
    if (![shard, shards, deadline].every(Number.isSafeInteger) || shard < 0 || shard >= shards || deadline < 1) {
        throw new Error("invalid shard or deadline");
    }

    const out = await realpath(args.out);
    const executable = await realpath(args.executable);
    const server = new URL(args["server-base"]);
    const parent = new URL("/common/blank.html", server);
    const manifest = JSON.parse(await readFile(join(out, "manifest.json"), "utf8"));
    const suiteManifest = await readFile(fileURLToPath(new URL(
        "../../../tests/wpt/webgl/tests/00_test_list.txt", import.meta.url,
    )), "utf8");
    const servedManifest = await fetch(new URL("/webgl/00_test_list.txt", server), { redirect: "error" });
    if (!servedManifest.ok || (await servedManifest.text()).replaceAll("\r\n", "\n") !== suiteManifest.replaceAll("\r\n", "\n")) {
        throw new Error("the served manifest does not match the local pinned import");
    }

    const cases = manifest.cases
        .filter(c => (args.profile === "all" || c.profile === args.profile) && c.test.includes(args.match))
        .filter((_, i) => i % shards === shard);
    if (!cases.length) throw new Error("no cases selected");
    const stem = join(out, `reference-${args.browser}-${shard}`);
    const journal = stem + ".jsonl";
    const selection = {
        browser: args.browser, executable, fixture_policy: fixturePolicy,
        import_commit: manifest.import_commit, origin: server.origin,
        profile: args.profile, match: args.match, shard, shards, deadline,
    };
    const results = await readPrior(journal, stem + ".json", selection);
    if (cases.every(testCase => results.has(CASE_KEY(testCase)))) {
        console.log(args.browser + ": all selected cases already recorded");
        return;
    }
    const firefoxRenderers = args.browser === "firefox" ? await firefoxGraphics(executable, out) : null;
    let browser;
    async function boot() {
        browser = await launchReference(args.browser, executable, parent.href, out);
        const identity = await initialIdentity(browser);
        await writeRun(stem + ".json", {
            ...selection,
            version: browser.version,
            mode: "headed",
            ...identity,
            ...(browser.devices ? { devices: browser.devices } : {}),
            ...(firefoxRenderers ? { driver_renderers: firefoxRenderers } : {}),
        });
        console.log(args.browser, JSON.stringify(firefoxRenderers ?? identity.contexts));
    }

    try {
        for (const [index, testCase] of cases.entries()) {
            const key = CASE_KEY(testCase);
            if (results.has(key)) continue;
            const target = pageUrl(server, testCase);
            const parameters = [target.href, deadline].map(value => JSON.stringify(value)).join(", ");
            if (!browser) await boot();
            let outcome;
            let restart = false;
            try {
                const output = await browser.evaluate(`(${runPage.toString()})(${parameters})`, deadline + 15000);
                outcome = JSON.parse(output);
            } catch (error) {
                if (!(error instanceof BrowserUnavailable)) throw error;
                outcome = { outcome: error.outcome, message: error.message, pass: 0, fail: 0 };
                restart = true;
            }
            const result = { ...testCase, ...outcome };
            await appendJournal(journal, JSON.stringify(result) + "\n");
            results.set(key, result);
            if (restart) {
                const interrupted = browser;
                browser = null;
                await interrupted.close();
            }
            if ((index + 1) % 100 === 0 || index + 1 === cases.length) {
                console.log(`${args.browser}: ${index + 1}/${cases.length} cases`);
            }
        }
    } finally {
        await browser?.close();
    }
}

main().catch(error => {
    console.error(error);
    process.exitCode = 1;
});
