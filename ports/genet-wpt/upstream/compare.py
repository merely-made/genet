# SPDX-License-Identifier: MPL-2.0
"""Run Genet and upstream WPT on one checkout and preserve both reports."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shlex
import shutil
import subprocess
import sys
from urllib.parse import urlsplit


WPT_REVISION = "4683b81f7b1e85c7ce7505ee5ff420417abe6bca"
WPT_MANIFEST_SHA256 = "0db9101ae94b5acb6ed7d9de470ea03c205680622ed17a32431253a221a2359d"
UPSTREAM_TYPES = ("reftest", "testharness", "test262", "crashtest", "wdspec", "aamtest")


def digest(path):
    checksum = hashlib.sha256()
    with path.open("rb") as file:
        for block in iter(lambda: file.read(1024 * 1024), b""):
            checksum.update(block)
    return checksum.hexdigest()


def check_corpus(root):
    def git(*args):
        return subprocess.check_output(["git", "-C", root, *args], text=True).strip()

    if Path(git("rev-parse", "--show-toplevel")).resolve() != root:
        raise ValueError("pass the root of the WPT checkout")
    if git("rev-parse", "HEAD") != WPT_REVISION:
        raise ValueError(f"this comparison requires WPT {WPT_REVISION}")
    if git("status", "--porcelain", "--untracked-files=normal"):
        raise ValueError("the pinned WPT checkout contains modified or extra inputs")


def selected_tests(root, manifest_path, subset):
    # Use this checkout's own parser for generated URLs and test kinds.
    sys.path.insert(0, str(root / "tools"))
    import localpaths  # noqa: F401 — registers WPT's vendored dependencies
    from manifest.manifest import load

    manifest = load(str(root), str(manifest_path))
    if manifest is None:
        raise ValueError(f"upstream could not read {manifest_path}")
    scope = subset.strip("/")
    parsed = urlsplit(scope)
    path = Path(parsed.path)
    if scope and (root / path).is_file():
        items = manifest.iterpath(str(path))
    elif scope and (root / path).is_dir():
        items = manifest.iterdir(str(path))
    else:
        # A generated test URL may have no corresponding source file; a URL
        # without a query or fragment selects every variant at that path.
        if scope and path.parent != Path("."):
            candidates = manifest.iterdir(str(path.parent))
        else:
            candidates = (item for kind, _, group in manifest.itertypes()
                          if kind not in ("support", "spec") for item in group)
        items = (item for item in candidates if not scope or item.id.lstrip("/") == scope or
                 urlsplit(item.id.lstrip("/")).path == scope)
    kinds = {}
    for item in items:
        if hasattr(item, "url"):
            url = urlsplit(item.url)
            if (not parsed.query or parsed.query == url.query) and (
                not parsed.fragment or parsed.fragment == url.fragment
            ):
                kinds[item.url] = item.item_type
    return kinds


def run(args):
    root = args.wpt_root.resolve()
    output = args.output.resolve()
    check_corpus(root)
    if output.is_relative_to(root):
        raise ValueError("write reports outside the WPT checkout")
    output.mkdir(parents=True, exist_ok=True)
    if any(output.iterdir()):
        raise ValueError("use an empty output directory for a new comparison")

    # Run the two executors serially so each owns its browser and WPT servers.
    manifest = output / "MANIFEST.json"
    venv = args.venv.resolve()
    wpt = [sys.executable, root / "wpt", "--venv", venv]
    def invoke(command, log, check=True, env=None):
        with (output / log).open("w", encoding="utf-8") as stream:
            result = subprocess.run(command, cwd=root, stdout=stream, stderr=subprocess.STDOUT, env=env)
        if check and result.returncode:
            raise RuntimeError(f"exit {result.returncode}, see {output / log}")
        return result.returncode

    if args.manifest is not None:
        shutil.copyfile(args.manifest, manifest)
        if digest(manifest) != WPT_MANIFEST_SHA256:
            raise ValueError("unrecognized manifest for this WPT revision; omit --manifest to rebuild it")
    else:
        invoke([*wpt, "manifest", "--no-download", "--rebuild", "--path", manifest], "manifest.log")
    corpus_sha = digest(manifest)
    kinds = selected_tests(root, manifest, args.subset)
    if not kinds:
        raise ValueError(f"no tests in the pinned manifest match {args.subset!r}")
    engine = {"bole": "boa", "vano": "nova"}[args.engine]
    genet = args.genet_wpt.resolve(strict=True)
    ortet = args.ortet.resolve(strict=True)
    launcher = args.webdriver_binary.resolve(strict=True) if args.webdriver_binary else None
    launcher_hash = digest(launcher) if launcher else None
    genet_hash, ortet_hash = digest(genet), digest(ortet)
    common = [args.subset, "--tests-root", root, "--manifest", manifest, "--engine", engine]
    lane_exits = {}
    for lane in ("testharness", "reftest"):
        ledger = output / f"genet-{lane}.json"
        command = [genet, lane, *common, "--write-expectations", ledger]
        env = None
        if lane == "testharness" and args.server_base:
            command.extend(["--server-base", args.server_base])
        if lane == "testharness" and args.spawn_server:
            command.append("--spawn-server")
            env = {**os.environ, "GENET_WPT_VENV": str(venv)}
        lane_exits[lane] = invoke(command, f"genet-{lane}.log", check=False, env=env)
        if lane_exits[lane] not in (0, 1) or not ledger.is_file():
            raise RuntimeError(f"Genet {lane} failed to produce a result map, see its log in {output}")
    invoke([genet, "conformance", *common,
            "--reftest-results", output / "genet-reftest.json",
            "--testharness-results", output / "genet-testharness.json",
            "--write-conformance", output / "genet-report.json"], "genet-report.log")

    upstream_path = output / "upstream-wptreport.json"
    selection = [args.subset] if args.subset else []
    if (root / urlsplit(args.subset.lstrip("/")).path).is_file():
        # Upstream selects runnable URLs. A single source can generate multiple
        # documents, including .window.html variants and .test262.html URLs.
        selected = output / "upstream-urls.txt"
        selected.write_text("".join(url + "\n" for url in sorted(kinds)
                                    if kinds[url] in UPSTREAM_TYPES), encoding="utf-8")
        selection = ["--include-file", selected]
    driver_args = ["--webdriver-binary", launcher] if launcher else []
    run_info_args = []
    if args.upstream_run_info:
        info_dir = args.upstream_run_info.resolve(strict=True)
        if not (info_dir / "mozinfo.json").is_file():
            raise ValueError("--upstream-run-info requires a directory containing mozinfo.json")
        run_info_args = ["--run-info", info_dir]
    raw_log = ["--log-raw", output / "upstream-events.jsonl"] if args.log_raw else []
    status = None
    upstream = {"results": []}
    if any(kind in UPSTREAM_TYPES for kind in kinds.values()):
        command = [
            *wpt, "run", "genet", *selection, "--binary", ortet, *driver_args, *run_info_args,
            "--binary-arg=--engine", f"--binary-arg={args.engine}",
            "--manifest", manifest, "--no-manifest-update", "--no-manifest-download",
            "--no-pause-after-test",
            "--log-wptreport", upstream_path, *raw_log,
            "--timeout-multiplier", str(args.timeout_multiplier), "--test-types", *UPSTREAM_TYPES,
        ]
        # AAM files do not have their own pytest.ini. Keep pytest discovery
        # inside this corpus when upstream launches it from a temp directory.
        pytest_root = shlex.quote("--rootdir=" + root.as_posix())
        upstream_env = {**os.environ, "PYTEST_ADDOPTS":
                        (os.environ.get("PYTEST_ADDOPTS", "") + " " + pytest_root).strip()}
        status = invoke(command, "upstream.log", check=False, env=upstream_env)
        if not upstream_path.is_file():
            raise RuntimeError(f"wptrunner produced no report (exit {status}), see {output / 'upstream.log'}")
        upstream = json.loads(upstream_path.read_bytes())
        if not upstream.get("results"):
            raise RuntimeError(f"wptrunner produced no test observations, see {output / 'upstream.log'}")
    check_corpus(root)
    if (digest(manifest), digest(genet), digest(ortet)) != (corpus_sha, genet_hash, ortet_hash):
        raise RuntimeError("the manifest or a tested binary changed during the comparison")
    if launcher and digest(launcher) != launcher_hash:
        raise RuntimeError("the WebDriver launcher changed during the comparison")

    authored = {}
    for lane in ("reftest", "testharness"):
        result = json.loads((output / f"genet-{lane}.json").read_bytes())
        if result["manifest_sha256"] != corpus_sha or result["runner_sha256"] != genet_hash:
            raise ValueError(f"Genet {lane} provenance differs from the run inputs")
        for url, record in result["tests"].items():
            key = "/" + url.lstrip("/")
            if kinds[key] == lane:
                details = {"status": record} if isinstance(record, str) else record
                authored[key] = {"lane": lane, **{
                    field: details[field] for field in ("status", "reason", "subtests_passed", "subtests_total")
                    if field in details
                }}
    observations = {}
    for row in upstream["results"]:
        observations.setdefault(row["test"], []).append({
            "status": row["status"],
            "subtests": [{"name": sub["name"], "status": sub["status"]} for sub in row.get("subtests", [])],
        })
    index = {
        "wpt_revision": WPT_REVISION, "manifest_sha256": corpus_sha, "engine": args.engine,
        "subset": args.subset, "genet_wpt_sha256": genet_hash, "ortet_sha256": ortet_hash,
        "webdriver_launcher_sha256": launcher_hash,
        "genet_platform": {"system": platform.system(), "machine": platform.machine()},
        "upstream_run_info": upstream.get("run_info"),
        "genet_testharness_server": "spawned" if args.spawn_server else args.server_base,
        "upstream_timeout_multiplier": args.timeout_multiplier,
        "authored_report": "genet-report.json", "upstream_report": upstream_path.name if status is not None else None,
        "authored_reftests": "genet-reftest.json", "authored_testharness": "genet-testharness.json",
        "upstream_test_types": list(UPSTREAM_TYPES),
        "genet_exit": lane_exits, "upstream_exit": status, "results": {
            url: {"type": kinds.get(url), "authored": authored.get(url),
                  "upstream": observations.get(url, [])}
            for url in sorted(kinds.keys() | observations.keys())
        },
    }
    (output / "comparison.json").write_text(json.dumps(index, indent=2) + "\n", encoding="utf-8")
    failed = any(row["status"] in ("fail", "error", "no-results") for row in authored.values())
    return status or max(int(failed), *lane_exits.values())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("wpt-root", "venv", "genet-wpt", "ortet", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--engine", choices=("bole", "vano"), required=True)
    parser.add_argument("--manifest", type=Path,
                        help="reuse the known full manifest for this WPT revision after checking its hash")
    parser.add_argument("--webdriver-binary", type=Path,
                        help="optional WebDriver launcher, e.g. a transport to the supplied Ortet binary")
    parser.add_argument("--upstream-run-info", type=Path,
                        help="directory containing the browser host's mozinfo.json for upstream WPT")
    server = parser.add_mutually_exclusive_group()
    server.add_argument("--server-base", help="external WPT origin on separate ports or another host")
    server.add_argument("--spawn-server", action="store_true", help="let Genet start and release its WPT server")
    parser.add_argument("--timeout-multiplier", type=float, default=1,
                        help="upstream test and native browser startup timeout multiplier")
    parser.add_argument("--log-raw", action="store_true", help="retain upstream process events and failure screenshots")
    parser.add_argument("subset", nargs="?", default="", help="manifest file or subtree (default: full corpus)")
    sys.exit(run(parser.parse_args()))
