# SPDX-License-Identifier: MPL-2.0
"""Drive/resume the production-host Genet WebGL census over wpt serve.

Build: cargo test --release -p genet-wpt --features webgl-tests --no-run
       cargo build --release -p genet-worker

Prepare once, run the displayed wpt serve command, then use the same origin for
both engines (run) and the two headed references (webgl_reference.mjs).
Use a distinct output directory for incompatible build or selection changes.
With run --diagnose, each invocation replays in a new diagnostics/ directory
under --out, with the same deadlines. Read progress-*.ndjson alongside
cpu-*.ndjson by PID, attempt and page. CPU is process-wide, not GPU time;
compare progress.dispatch_us and in_flight_ms to the monotonic elapsed_ms.
Discard a torn final sidecar line after a kill. Neither stream is scored.
"""

import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import subprocess
import threading
import time
import uuid
from urllib.request import HTTPRedirectHandler, ProxyHandler, build_opener

from webgl_manifest import SUITE_ROOT, file_digest, manifest, write_fixed

TEST = "webgl_census::webgl_conformance_census"
ATTEMPT = "GENET_WEBGL_DIAGNOSTIC_ATTEMPT"
SAMPLE_LIMIT = 256 * 1024  # bytes per sidecar per page


def cli():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("prepare", help="write the case manifest and wpt serve alias file")
    comparison = commands.add_parser("compare", help="compare both engines with both headed references")
    comparison.add_argument("--ledger", type=Path, help="write per-case classifications to a new JSONL file")
    comparison.add_argument("--baseline-out", type=Path, help="read a sealed matched baseline and flag joint-reference regressions")
    comparison.add_argument(
        "--references-only",
        action="store_true",
        help="report browser health and agreement without reading Genet journals",
    )
    run = commands.add_parser("run", help="drive one Genet engine and shard")
    run.add_argument("--binary", type=Path, required=True)
    run.add_argument("--engine", choices=["bole", "vano"], required=True)
    run.add_argument("--worker-helper", type=Path, help="path to the genet-worker-process binary")
    run.add_argument("--server-base", required=True)
    run.add_argument("--profile", choices=["all", "1", "2"], default="all")
    run.add_argument("--match", help="case path substring, for a focused run")
    run.add_argument("--shard", type=int, default=0)
    run.add_argument("--shards", type=int, default=1)
    run.add_argument("--deadline", type=int, default=10)
    run.add_argument("--watchdog", type=int, default=90)
    run.add_argument("--diagnose", action="store_true", help="replay separately with bounded progress and CPU samples")
    args = parser.parse_args()
    if args.command == "run":
        if not 0 <= args.shard < args.shards:
            parser.error("shard index must be smaller than shard count")
        if not 0 < args.deadline < args.watchdog:
            parser.error("watchdog must be longer than a positive drive deadline")
    return args


def prepare(out, cases):
    out.mkdir(parents=True, exist_ok=True)
    write_fixed(out / "manifest.json", cases)
    aliases = out / "aliases.txt"
    expected = f"/webgl/, {SUITE_ROOT.as_posix()}\n"
    if aliases.is_file() and aliases.read_text(encoding="utf-8") != expected:
        raise ValueError(f"{aliases} already points to a different import mount")
    if not aliases.exists():
        aliases.write_text(expected, encoding="utf-8")
    return aliases


class DirectMount(HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def check_mount(origin):
    opener = build_opener(ProxyHandler({}), DirectMount())
    with opener.open(origin + "/webgl/00_test_list.txt", timeout=10) as response:
        local = (SUITE_ROOT / "00_test_list.txt").read_text(encoding="utf-8")
        remote = response.read().decode("utf-8").replace("\r\n", "\n")
        if remote != local:
            raise ValueError("the served manifest does not match the local pinned import")


def key(record):
    return record["profile"], record["test"]


def read_journal(path, offset=0):
    done = {}
    pending = None
    if not path.is_file():
        return done, pending
    with path.open("rb") as source:
        source.seek(offset)
        for line in source:
            try:
                record = json.loads(line)
            except (json.JSONDecodeError, UnicodeDecodeError):
                # A killed worker can leave a torn final line.
                continue
            if "start" in record:
                pending = record["profile"], record["start"]
            elif "test" in record:
                done[key(record)] = record
                pending = None
    return done, pending


def resume_line(path):
    if path.is_file() and path.stat().st_size > 0:
        with path.open("r+b") as file:
            file.seek(-1, os.SEEK_END)
            if file.read(1) != b"\n":
                file.write(b"\n")


def process_cpu_ms(pid):
    """Cumulative child user + kernel time, independent of JS or GL progress."""
    if os.name == "nt":
        import ctypes
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel.OpenProcess.restype = ctypes.c_void_p
        handle = ctypes.c_void_p(kernel.OpenProcess(0x1000, 0, pid))  # QUERY_LIMITED_INFORMATION
        if not handle:
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            times = [ctypes.c_uint64() for _ in range(4)]
            if not kernel.GetProcessTimes(handle, *(ctypes.byref(t) for t in times)):
                raise ctypes.WinError(ctypes.get_last_error())
            return (times[2].value + times[3].value) // 10_000  # FILETIME ticks
        finally:
            kernel.CloseHandle(handle)
    # Strip the (possibly parenthesized) executable name. Fields 14 and 15
    # are user/system ticks, counting from field 3 after that prefix.
    stat = Path(f"/proc/{pid}/stat").read_bytes().rsplit(b") ", 1)[1].split()
    return (int(stat[11]) + int(stat[12])) * 1000 // os.sysconf("SC_CLK_TCK")


def sample_worker(pid, engine, attempt, journal, offset, stop):
    """Read-only observer. Never wait on the worker or send it a request."""
    pending = sink = None
    page = -1
    try:
        while not stop.wait(0.5):
            if not journal.exists():
                continue
            # Do not consume partial records or a previous worker's results.
            with journal.open("rb") as source:
                source.seek(offset)
                for line in source:
                    if not line.endswith(b"\n"):
                        break
                    offset += len(line)
                    record = json.loads(line)
                    if "start" in record:
                        page += 1
                        pending = record
                        if sink:
                            sink.close()
                        sink = journal.with_suffix(f".cpu-{attempt}-{page}.ndjson").open("xb", buffering=0)
                        start = time.monotonic()
                        base_cpu = process_cpu_ms(pid)
                    elif "test" in record:
                        pending = None
            if pending:
                sample = {
                    "engine": engine, "attempt": attempt, "pid": pid,
                    "profile": pending["profile"], "path": pending["start"],
                    "elapsed_ms": round(1000 * (time.monotonic() - start)),
                    "cpu_ms": process_cpu_ms(pid) - base_cpu,
                }
                data = (json.dumps(sample) + "\n").encode()
                if sink.tell() + len(data) <= SAMPLE_LIMIT:
                    sink.write(data)
                else:
                    pending = None
    except (OSError, ValueError) as error:
        if not stop.is_set():
            print(f"worker {pid}: external sampling stopped ({error})")
    finally:
        if sink:
            sink.close()


def crash_outcome(code, log, offset):
    # STATUS_NO_MEMORY or STATUS_COMMITMENT_LIMIT, or Rust's host allocator
    # abort in this child's stderr. A SIGKILL alone does not prove OOM.
    if os.name == "nt" and code in (0xC0000017, 0xC000012D):
        return "host-oom"
    with log.open("rb") as source:
        source.seek(max(offset, log.stat().st_size - 4096))
        if re.search(rb"(?m)^memory allocation of \d+ bytes failed\r?$", source.read()):
            return "host-oom"
    return "crash"


def run_worker(args, env, journal, log):
    resume_line(journal)
    start_offset = journal.stat().st_size if journal.is_file() else 0
    size = start_offset
    last_change = time.monotonic()
    with log.open("ab") as stream:
        log_offset = stream.tell()
        worker = subprocess.Popen(
            [str(args.binary), "--ignored", "--exact", TEST, "--nocapture"],
            env=env, stdout=stream, stderr=subprocess.STDOUT,
        )
        observer = None
        try:
            if ATTEMPT in env:
                stop = threading.Event()
                observer = threading.Thread(
                    target=sample_worker, daemon=True,
                    args=(worker.pid, args.engine, int(env[ATTEMPT]), journal, start_offset, stop),
                )
                observer.start()
            while worker.poll() is None:
                current = journal.stat().st_size if journal.is_file() else 0
                if current != size:
                    size = current
                    last_change = time.monotonic()
                elif time.monotonic() - last_change > args.watchdog:
                    worker.kill()
                    worker.wait(timeout=10)
                    return "hang", start_offset
                time.sleep(0.5)
            failure = crash_outcome(worker.returncode, log, log_offset) if worker.returncode else None
            return failure, start_offset
        finally:
            if observer:
                stop.set()
                observer.join(timeout=0.25)
            if worker.poll() is None:
                worker.kill()
                worker.wait(timeout=10)


def census(args, corpus):
    origin = args.server_base.rstrip("/")
    check_mount(origin)
    args.binary = args.binary.resolve(strict=True)
    helper = args.worker_helper
    if helper is None and "GENET_WORKER_HELPER" in os.environ:
        helper = Path(os.environ["GENET_WORKER_HELPER"])
    if helper is not None:
        helper = helper.resolve(strict=True)
    else:
        worker_exe = "genet-worker-process.exe" if os.name == "nt" else "genet-worker-process"
        helpers = [parent / worker_exe for parent in args.binary.parents[:2]]
        helper = next((candidate for candidate in helpers if candidate.is_file()), None)
    cases = [
        case for case in corpus["cases"]
        if (args.profile == "all" or case["profile"] == args.profile)
        and (args.match is None or args.match in case["test"])
    ][args.shard::args.shards]
    if not cases:
        raise ValueError("no cases selected")

    out = args.out
    diagnose = getattr(args, "diagnose", False)
    if diagnose:
        out = out / "diagnostics" / uuid.uuid4().hex
        out.mkdir(parents=True, exist_ok=False)
        print(f"Diagnostic replay (unscored): {out}", flush=True)
    stem = out / f"{args.engine}-{args.shard}"
    journal = stem.with_suffix(".jsonl")
    log = stem.with_suffix(".log")
    list_path = stem.with_suffix(".list")
    if journal.exists() and not stem.with_suffix(".json").is_file():
        raise ValueError(f"{journal} has no matching run metadata; choose another output")
    write_fixed(stem.with_suffix(".json"), {
        **({"diagnostic": True} if diagnose else {}),
        "fixture_policy": "wpt-cross-origin-images-v1",
        "binary_sha256": file_digest(args.binary),
        "worker_helper_sha256": file_digest(helper) if helper else None,
        "engine": args.engine,
        "origin": origin,
        "profile": args.profile,
        "match": args.match,
        "shard": args.shard,
        "shards": args.shards,
        "deadline": args.deadline,
        "watchdog": args.watchdog,
    })
    env = dict(
        os.environ,
        GENET_WEBGL_CENSUS_LIST=str(list_path),
        GENET_WEBGL_CENSUS_OUT=str(journal),
        GENET_WEBGL_CENSUS_ENGINE=args.engine,
        GENET_WEBGL_CENSUS_SERVER_BASE=origin,
        GENET_WEBGL_CENSUS_DEADLINE=str(args.deadline),
    )

    if helper:
        env["GENET_WORKER_HELPER"] = str(helper)
    env.pop(ATTEMPT, None)  # scored runs never inherit instrumentation

    done, _ = read_journal(journal)
    remaining = [case for case in cases if key(case) not in done]
    attempt = 0
    while remaining:
        if diagnose:
            attempt += 1
            env[ATTEMPT] = str(attempt)
        list_path.write_text(
            "".join(f"{profile}\t{path}\n" for profile, path in map(key, remaining)),
            encoding="utf-8",
        )
        failure, start_offset = run_worker(args, env, journal, log)
        updated, pending = read_journal(journal, start_offset)
        in_run = {key(case) for case in remaining}
        if failure is not None:
            if pending not in in_run or pending in updated:
                raise RuntimeError(f"worker {failure} outside a page; see {log}")
            profile, path = pending
            result = {"test": path, "profile": profile, "outcome": failure, "pass": 0, "fail": 0}
            resume_line(journal)
            with journal.open("a", encoding="utf-8") as file:
                file.write(json.dumps(result) + "\n")
            updated[pending] = result
        remaining = [case for case in remaining if key(case) not in updated]
        if remaining and failure is None:
            raise RuntimeError(f"worker returned without reporting all cases; see {log}")
        done.update(updated)

    for profile in ("1", "2"):
        results = [done[key(case)] for case in cases if case["profile"] == profile]
        if not results:
            continue
        summary = Counter(record["outcome"] for record in results)
        passes = sum(r["outcome"] == "ran" and r["pass"] > 0 and not r["fail"] for r in results)
        print(f"{args.engine} WebGL {profile}: {passes}/{len(results)} all-pass; {dict(summary)}")


def engine_reports(out, engine):
    done = {}
    for journal in out.glob(f"{engine}-[0-9]*.jsonl"):
        shard, _ = read_journal(journal)
        if done.keys() & shard.keys():
            raise ValueError(f"overlapping shards for {engine}: {journal}")
        done.update(shard)
    return done


def page_passed(report):
    return report["outcome"] == "ran" and report["pass"] > 0 and report["fail"] == 0


def ref_verdict(report):
    if not report or report["outcome"] != "ran":
        return None
    if report["fail"]:
        return "fail"
    return "pass" if report["pass"] else None



def reference_classification(chromium, firefox):
    if chromium is None or firefox is None:
        return "reference-unscored"
    if chromium != firefox:
        return "suspect-reference-disagreement"
    return "reference-joint-pass" if chromium == "pass" else "reference-joint-failure"


ABSENT_EXTENSION = re.compile(r"No ((?:ANGLE|EXT|KHR|NV|OES|OVR|WEBGL)_[A-Za-z0-9_]+) support -- this is legal\.?$")

# The frozen reporter retained only the last assertion (usually the JS-test
# epilogue). In this pinned WebGL 1 fixture only the no-ANGLE branch passes with
# exactly five Khronos assertions and reaches that epilogue.
ANGLE_ABSENT = ("1", "conformance/extensions/angle-instanced-arrays.html")
EXTENSION_CATALOG = "conformance/extensions/get-extension.html"
AUDITED_IMPORT = "eeeb0204fc382851ac984a348f920e0d99927abb"


def pass_coverage(target, report, chromium, import_commit):
    absent = set((report.get("khronos") or {}).get("absent_extensions", []))
    last = (report.get("last_subtest") or {}).get("name", "")
    if marker := ABSENT_EXTENSION.fullmatch(last):
        absent.add(marker[1])
    if (import_commit == AUDITED_IMPORT and target == ANGLE_ABSENT
            and report["pass"] == 5 and last == "successfullyParsed is true"):
        absent.add("ANGLE_instanced_arrays")
    if absent:
        if ref_verdict(chromium) == "pass" and report["pass"] >= chromium["pass"]:
            return "extension-absent-parity", sorted(absent)
        return "extension-absent", sorted(absent)
    if (import_commit == AUDITED_IMPORT and target[1] == EXTENSION_CATALOG
            and report["pass"] == 1 and last == "successfullyParsed is true"):
        return "extension-catalog-empty", []
    if ref_verdict(chromium) == "pass" and report["pass"] < chromium["pass"]:
        if import_commit == AUDITED_IMPORT and target[1] == EXTENSION_CATALOG:
            # Its entire assertion body iterates the advertised extension list.
            return "extension-catalog-shortfall", []
        return "shorter-assertion-count", []
    return "all-pass", []


def stop_class(report):
    if report["outcome"] == "ran":
        return None
    message = (report.get("message") or "").lower()
    if "invalid webgl resource" in message:
        return "invalid-webgl-resource"
    if "unbound method" in message:
        return "unbound-method"
    if any(phrase in message for phrase in ("not callable", "not a callable", "not a function")):
        return "noncallable-value"
    return report.get("reason") or report["outcome"]


def compare(out, ledger, references_only=False, baseline_out=None):
    corpus = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
    browsers = {
        browser: engine_reports(out, f"reference-{browser}")
        for browser in ("chromium", "firefox")
    }
    engines = {} if references_only else {
        engine: engine_reports(out, engine) for engine in ("bole", "vano")
    }
    if baseline_out and json.loads((baseline_out / "manifest.json").read_text(encoding="utf-8")) != corpus:
        raise ValueError("the baseline and candidate manifests differ")
    baselines = {engine: engine_reports(baseline_out, engine) for engine in engines} if baseline_out else {}
    profiles = ("1", "2")
    browser_outcomes = {(browser, profile): Counter() for browser in browsers for profile in profiles}
    browser_verdicts = {(browser, profile): Counter() for browser in browsers for profile in profiles}
    reference_summary = {profile: Counter() for profile in profiles}
    genet_summary = {(engine, profile): Counter() for engine in engines for profile in profiles}
    native_coverage = {(engine, profile): Counter() for engine in engines for profile in profiles}
    stops = {(engine, profile): Counter() for engine in engines for profile in profiles}
    regressions = {(engine, profile): 0 for engine in engines for profile in profiles}

    classifications = []
    for case in corpus["cases"]:
        target = key(case)
        profile = case["profile"]
        verdicts = {}
        for browser, reports in browsers.items():
            result = reports.get(target)
            verdict = ref_verdict(result)
            browser_outcomes[browser, profile][result["outcome"] if result else "missing"] += 1
            browser_verdicts[browser, profile][verdict or "unscored"] += 1
            verdicts[browser] = verdict
        reference = reference_classification(verdicts["chromium"], verdicts["firefox"])
        reference_summary[profile][reference] += 1

        decisions = {}
        details = {}
        for engine, reports in engines.items():
            report = reports.get(target)
            passed = bool(report and page_passed(report))
            coverage = None
            absent = []
            if passed:
                coverage, absent = pass_coverage(
                    target, report, browsers["chromium"].get(target), corpus["import_commit"],
                )
                native_coverage[engine, profile][coverage] += 1
            stop = stop_class(report) if report else None
            if stop:
                stops[engine, profile][stop] += 1
            baseline = baselines.get(engine, {}).get(target)
            regression = bool(
                reference == "reference-joint-pass" and baseline and page_passed(baseline)
                and report and not passed
            )
            regressions[engine, profile] += regression
            if reference != "reference-joint-pass":
                verdict = reference
            elif report is None:
                verdict = "genet-unscored"
            elif passed:
                matched = coverage in ("all-pass", "extension-absent-parity")
                verdict = "genet-pass" if matched else f"genet-pass-{coverage}"
            else:
                verdict = "genet-gap"
            genet_summary[engine, profile][verdict] += 1
            decisions[engine] = verdict
            if report is not None:
                chromium = browsers["chromium"].get(target)
                details[engine] = {
                    "outcome": report["outcome"], "pass": report["pass"], "fail": report["fail"],
                    "chromium_pass": chromium["pass"] if chromium else None,
                    "coverage": coverage, "absent_extensions": absent, "stop": stop,
                    "message": report.get("message"), "regression": regression,
                }
        classification = {**case, **verdicts, "reference": reference, **decisions}
        if details:
            classification["genet"] = details
        classifications.append(classification)

    if ledger:
        with ledger.open("x", encoding="utf-8") as stream:
            for classification in classifications:
                stream.write(json.dumps(classification) + "\n")
    for (browser, profile), outcomes in browser_outcomes.items():
        verdicts = browser_verdicts[browser, profile]
        health = {
            "expected": sum(outcomes.values()),
            "recorded": sum(outcomes.values()) - outcomes["missing"],
            "all_pass": verdicts["pass"],
            "failed": verdicts["fail"],
            "unscored": verdicts["unscored"],
            "outcomes": dict(outcomes),
        }
        print(f"{browser} WebGL {profile}: {json.dumps(health, sort_keys=True)}")
    for profile, counts in reference_summary.items():
        print(f"reference agreement WebGL {profile}: {json.dumps(dict(counts), sort_keys=True)}")
    for (engine, profile), counts in genet_summary.items():
        print(f"{engine} WebGL {profile}: {json.dumps(dict(counts), sort_keys=True)}")
        report = {
            "native_passing_coverage": dict(native_coverage[engine, profile]),
            "stop_classes": dict(stops[engine, profile]),
        }
        if baseline_out:
            report["joint_reference_regressions"] = regressions[engine, profile]
        print(f"{engine} WebGL {profile} evidence: {json.dumps(report, sort_keys=True)}")


def main():
    args = cli()
    args.out = args.out.resolve()
    if args.command == "compare":
        compare(args.out, args.ledger, args.references_only, args.baseline_out)
        return
    corpus = manifest()
    aliases = prepare(args.out, corpus)
    if args.command == "prepare":
        print(f"From tests/wpt/tests: python wpt serve --alias_file \"{aliases}\"")
        print(f"{corpus['unique_pages']} imported URLs; profile counts: {corpus['case_counts']}")
    else:
        census(args, corpus)


if __name__ == "__main__":
    main()
