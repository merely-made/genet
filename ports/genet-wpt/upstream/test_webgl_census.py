# SPDX-License-Identifier: MPL-2.0
"""Controls for the WebGL runner and comparison ledger."""

import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import webgl_census as census


class CoverageTests(unittest.TestCase):
    def test_absence_requires_a_passing_reference_and_enough_checks(self):
        name = "EXT_disjoint_timer_query"
        target = ("2", "conformance/extensions/ext-disjoint-timer-query.html")
        report = {"outcome": "ran", "pass": 3, "fail": 0, "khronos": {"absent_extensions": [name]}}
        for passes, failures, expected in [
            (3, 0, "extension-absent-parity"), (2, 0, "extension-absent-parity"),
            (73, 0, "extension-absent"), (3, 1, "extension-absent"), (0, 0, "extension-absent"),
        ]:
            reference = {"outcome": "ran", "pass": passes, "fail": failures}
            with self.subTest(reference=reference):
                self.assertEqual(census.pass_coverage(target, report, reference, None), (expected, [name]))
        self.assertEqual(census.pass_coverage(target, report, None, None), ("extension-absent", [name]))
        self.assertEqual(census.pass_coverage(target, {**report, "khronos": None}, report, None),
                         ("all-pass", []))

    def test_joint_verdict_keeps_coverage_and_browser_disagreement(self):
        with tempfile.TemporaryDirectory() as folder:
            out = Path(folder)
            cases = [{"profile": "2", "test": key} for key in ("match", "short", "disagree", "missing")]
            census.write_fixed(out / "manifest.json", {"cases": cases, "import_commit": "control"})
            passed = {"outcome": "ran", "pass": 3, "fail": 0}
            for name in ("bole", "vano", "reference-chromium", "reference-firefox"):
                with (out / f"{name}-0.jsonl").open("x", encoding="utf-8") as stream:
                    for case in cases:
                        result = {**case, **passed}
                        if name == "reference-firefox":
                            if case["test"] == "missing":
                                continue
                            if case["test"] == "disagree":
                                result["fail"] = 1
                        elif name == "reference-chromium":
                            if case["test"] == "short":
                                result["pass"] = 73
                        else:
                            result["khronos"] = {"absent_extensions": ["EXT_disjoint_timer_query"]}
                        print(json.dumps(result), file=stream)
            ledger = out / "ledger.jsonl"
            with redirect_stdout(io.StringIO()):
                census.compare(out, ledger)
            match, short, disagreement, missing = map(json.loads, ledger.read_text().splitlines())
            for engine in ("bole", "vano"):
                self.assertEqual(match[engine], "genet-pass")
                proof = match["genet"][engine]
                self.assertEqual(proof["coverage"], "extension-absent-parity")
                self.assertEqual(proof["absent_extensions"], ["EXT_disjoint_timer_query"])
                self.assertEqual(short[engine], "genet-pass-extension-absent")
                self.assertEqual(disagreement[engine], "suspect-reference-disagreement")
                self.assertEqual(missing[engine], "reference-unscored")


# A real child writes the same start/terminal wire records as the ignored test.
# These synthetic controls do not require a device, browser or a WPT server.
CHILD = r"""
import json, os, signal, sys, time
from pathlib import Path

out = Path(os.environ['GENET_WEBGL_CENSUS_OUT'])
assert ('GENET_WEBGL_DIAGNOSTIC_ATTEMPT' in os.environ) == ('diagnostics' in out.parts)
with out.open('a') as journal:
    for line in Path(os.environ['GENET_WEBGL_CENSUS_LIST']).read_text().splitlines():
        profile, name = line.split('\t')
        print(json.dumps(dict(profile=profile, start=name)), file=journal, flush=True)
        if name == 'stall':
            # A heartbeat thread can keep writing while JS is stalled.
            with out.with_suffix('.pulse').open('a') as pulse:
                for i in range(150):
                    print(i, file=pulse, flush=True)
                    time.sleep(.05)
            sys.exit(1)
        elif name == 'torn':
            print('{"test":', file=journal, flush=True, end='')
            os.kill(os.getpid(), signal.SIGTERM)
        elif name == 'host':
            print('memory allocation of 67108864 bytes failed', file=sys.stderr, flush=True)
            os._exit(3)
        elif name == 'unknown':
            print('GL_OUT_OF_MEMORY', file=sys.stderr, flush=True)
            os._exit(3)
        elif name == 'busy':
            end = time.monotonic() + 1.75
            while time.monotonic() < end:
                pass
        bad = int(name == 'gl')
        result = dict(profile=profile, test=name, outcome='ran', fail=bad)
        result['pass'] = 1 - bad
        if bad:
            result['message'] = 'GL_OUT_OF_MEMORY'
        print(json.dumps(result), file=journal, flush=True)
"""


class WorkerTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.out = Path(temp.name)
        self.args = SimpleNamespace(
            binary=Path(sys.executable), worker_helper=None, server_base='http://web-platform.test',
            engine='bole', shard=0, shards=1, profile='all', match=None,
            deadline=1, watchdog=2, out=self.out, diagnose=False,
        )

    def replay(self, names):
        spawn = subprocess.Popen

        def launch(argv, **kwargs):
            # A Windows venv launcher spawns another process. Sample and
            # terminate the actual child, not a waiting launcher.
            exe = getattr(sys, "_base_executable", sys.executable)
            return spawn([exe, '-c', CHILD], **kwargs)

        corpus = {"cases": [{"profile": "2", "test": name} for name in names]}
        with (patch.object(census, 'check_mount'), patch.dict(os.environ, {census.ATTEMPT: "99"}),
              patch.object(census.subprocess, 'Popen', side_effect=launch) as mock,
              redirect_stdout(io.StringIO())):
            census.census(self.args, corpus)
            return mock.call_count

    def test_kill_partial_record_resume_and_host_vs_gl_errors(self):
        names = ['torn', 'host', 'unknown', 'gl', 'clean']
        self.assertEqual(self.replay(names), 4)
        journal = self.out / 'bole-0.jsonl'
        before = journal.read_bytes()
        self.assertEqual(self.replay(names), 0)
        self.assertEqual(journal.read_bytes(), before)
        self.assertIn(b'{"test":\n', before.replace(b'\r\n', b'\n'))
        self.assertEqual(before.count(b'"outcome"'), len(names))
        done, pending = census.read_journal(journal)
        self.assertIsNone(pending)
        self.assertEqual([done['2', name]['outcome'] for name in names],
                         ['crash', 'host-oom', 'crash', 'ran', 'ran'])
        self.assertEqual(done['2', 'gl']['fail'], 1)
        self.assertEqual(done['2', 'clean']['pass'], 1)

    def test_external_samples_and_heartbeats_never_reset_the_watchdog(self):
        self.replay(['clean'])
        frozen = {p: p.read_bytes() for p in self.out.iterdir()}
        self.args.diagnose = True
        with patch.object(census, 'SAMPLE_LIMIT', 550):
            self.assertEqual(self.replay(['stall', 'clean']), 2)
        replay, = (self.out / 'diagnostics').iterdir()
        journal = replay / 'bole-0.jsonl'
        self.assertGreater(len(journal.with_suffix('.pulse').read_bytes()), 5)
        done, pending = census.read_journal(journal)
        self.assertIsNone(pending)
        self.assertEqual(done['2', 'stall']['outcome'], 'hang')
        self.assertEqual(done['2', 'clean']['pass'], 1)
        cpu = journal.with_suffix('.cpu-1-0.ndjson')
        self.assertLessEqual(cpu.stat().st_size, 550)
        samples = list(map(json.loads, cpu.read_text().splitlines()))
        self.assertTrue(samples and all(s['path'] == 'stall' for s in samples))
        self.assertEqual(census.engine_reports(self.out, 'bole').keys(), {('2', 'clean')})
        self.assertEqual(self.replay(['busy']), 1)
        other, = set((self.out / 'diagnostics').iterdir()) - {replay}
        last = json.loads((other / cpu.name).read_text().splitlines()[-1])
        self.assertEqual(last['path'], 'busy')
        self.assertGreater(last['cpu_ms'], 0)
        self.assertEqual(frozen, {p: p.read_bytes() for p in frozen})
