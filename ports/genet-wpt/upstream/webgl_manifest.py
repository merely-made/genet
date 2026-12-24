from dataclasses import dataclass
from functools import cache
import hashlib
import json
from pathlib import Path
import posixpath
import subprocess

VERSIONS = {"1": (1, 0, 4), "2": (2, 0, 1)}


def suite_state(path):
    """What Eidetic's `house` says of a suite in paredros. It fails if a file was changed."""
    command = ["house", "suites", "state", path]
    return json.loads(subprocess.check_output(command, cwd=Path(__file__).parent, text=True))


@cache
def suite_root():
    return Path(suite_state("wpt/webgl/tests")["folder"])


def version(value):
    parts = tuple(int(part) for part in value.split("."))
    return (parts + (0, 0))[:3]


@dataclass(frozen=True)
class Page:
    path: str
    minimum: tuple
    maximum: tuple | None

    def admitted_at(self, target):
        return target >= self.minimum and (self.maximum is None or target <= self.maximum)


def read_pages(root, path="00_test_list.txt", minimum=(1, 0, 0), maximum=None, active=()):
    if path in active:
        raise ValueError(f"cyclic test manifest: {path}")
    for number, line in enumerate((root / path).read_text(encoding="utf-8").splitlines(), 1):
        line = line.strip()
        if not line or line.startswith(("#", ";", "//")):
            continue

        words = iter(line.split())
        lower, upper, name = minimum, maximum, []
        for word in words:
            match word:
                case "--min-version":
                    lower = version(next(words))
                case "--max-version":
                    upper = version(next(words))
                case "--slow":
                    pass
                case option if option.startswith("-"):
                    raise ValueError(f"{path}:{number}: unknown option {option}")
                case _:
                    name.append(word)
        if not name:
            raise ValueError(f"{path}:{number}: missing path")

        entry = posixpath.normpath(posixpath.join(posixpath.dirname(path), " ".join(name)))
        if entry.startswith(("../", "/")) or not (root / entry).is_file():
            raise ValueError(f"{path}:{number}: invalid or missing input {entry}")
        if entry.endswith(".txt"):
            yield from read_pages(root, entry, lower, upper, (*active, path))
        else:
            yield Page(entry, lower, upper)


def manifest():
    suite = suite_root()
    pages = list(read_pages(suite))
    unique = {page.path for page in pages}
    if len(unique) != len(pages):
        raise ValueError("duplicate HTML path in the Khronos test tree")
    cases = [
        {"profile": profile, "test": page.path}
        for profile, target in VERSIONS.items()
        for page in pages if page.admitted_at(target)
    ]
    paths_by_profile = {
        profile: {case["test"] for case in cases if case["profile"] == profile}
        for profile in VERSIONS
    }
    if set.union(*paths_by_profile.values()) != unique:
        raise ValueError("an imported test belongs to neither claimed WebGL version")
    return {
        "import_commit": (suite.parent / "tools/COMMIT").read_text(encoding="utf-8").strip(),
        "unique_pages": len(unique),
        "case_counts": {profile: len(paths) for profile, paths in paths_by_profile.items()},
        "webgl2_only": len(paths_by_profile["2"] - paths_by_profile["1"]),
        "versions": {profile: ".".join(map(str, target)) for profile, target in VERSIONS.items()},
        "cases": cases,
    }


def file_digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write_fixed(path, data):
    rendered = json.dumps(data, indent=2) + "\n"
    if path.exists() and path.read_text(encoding="utf-8") != rendered:
        raise ValueError(f"{path} already describes a different run; choose another output")
    if not path.exists():
        path.write_text(rendered, encoding="utf-8")
