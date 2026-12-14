# SPDX-License-Identifier: MPL-2.0
"""Controls for the WebGL runner and comparison ledger."""

import io
import json
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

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
