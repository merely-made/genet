import os
from pathlib import Path
import subprocess

CHECKOUT = Path(__file__).resolve().parents[2]
VARIABLE = "GENET_WPT_TESTS_ROOT"
HARNESS = "resources/testharness.js"


def git(folder, *arguments):
    env = {key: value for key, value in os.environ.items() if key not in ("GIT_DIR", "GIT_WORK_TREE")}
    return subprocess.check_output(["git", "-C", str(folder), *arguments], env=env, text=True).strip()


def tests_root():
    named = os.environ.get(VARIABLE)
    if named:
        root = Path(named).resolve()
        fix = f"{VARIABLE} must name a wpt/tests folder"
    else:
        shared = git(CHECKOUT, "rev-parse", "--path-format=absolute", "--git-common-dir")
        paredros = Path(shared).parent.with_name("paredros")
        root = paredros / "wpt" / "tests"
        fix = f'get them with: git clone https://github.com/merely-made/paredros.git "{paredros}"'
    if not (root / HARNESS).is_file():
        raise SystemExit(f"the web tests are missing: there is no {HARNESS} in {root}\n{fix}")
    return root


def tests_commit():
    return git(tests_root(), "rev-parse", "HEAD")
