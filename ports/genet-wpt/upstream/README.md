# Comparing Genet with upstream WPT

`compare.py` runs the Genet testharness and authored reftest comparison, then
launches upstream wptrunner against Ortet. Both executors receive the same
manifest and source revision. The upstream product uses WPT's WebDriver
executors for testharness, Test262, reftest, crashtest, accessibility mapping
and WebDriver specification tests.
Genet's own runs read the copy in [paredros](https://github.com/merely-made/paredros),
which came from Servo.

Use a clean checkout of web-platform-tests at
`4683b81f7b1e85c7ce7505ee5ff420417abe6bca`. Build `genet-wpt` and native
`ortet` with its scripted engine, and configure the WPT hostnames on the test
machine as described in [WPT's local setup](https://web-platform-tests.org/running-tests/from-local-system.html).
For HTTPS runs the host transport must trust the WPT test CA. Use a Python
virtual environment for the pinned tree's dependencies and the Genet product.

From this directory, with that environment active:

```sh
python -m pip install --no-deps .
python compare.py --wpt-root "$WPT_ROOT" --venv "$VIRTUAL_ENV" \
  --genet-wpt "$GENET_WPT" --ortet "$ORTET" --engine bole \
  --output "$RESULTS" css/css-text/text-align
```

The last argument selects a manifest file or directory. Omitting it selects
the full corpus. Choose `vano` for a native build with the `scripted-nova`
feature. Build `genet-wpt` with `netfetch` for live origins. Use
`--spawn-server` to let Genet release its local WPT server before upstream
starts its servers, or `--server-base` for a separate origin. For a debug browser,
`--timeout-multiplier` scales upstream’s startup and test deadlines. The
comparison records this value alongside the results. A separate test machine
can use `--webdriver-binary` for its transport launcher, with `--ortet` pointing
to a copy of the native binary under test. The launcher must start that binary
and provide access to the WPT origins. When the browser runs on another
platform, pass `--upstream-run-info DIRECTORY` with its `mozinfo.json`.
Upstream uses these values when selecting platform-specific expectations.
The comparison records both the local Genet platform and upstream's run info.

Each run rebuilds the manifest from the pinned checkout. Supplying
`--manifest` reuses a full manifest with the recorded digest for this revision.

`genet-report.json` contains Genet's canonical counts. The per-test maps retain
authored thresholds, the GPU tolerance diagnostic and the upstream scoring
projection where available. `upstream-wptreport.json` contains the actual
browser observations from upstream. `comparison.json` links those files and
records test URLs, selected engine, corpus revision, manifest and binary hashes,
and the upstream exit status. The index includes selected manifest URLs even
when neither executor observed them. An empty upstream observation list means the
executor supplied no result for that URL. A testharness file's upstream
`OK` describes harness completion; its individual assertion results appear
in `subtests`. A selection containing only types without an upstream executor
records a null upstream report and exit status. The comparison exits nonzero
on an execution error, a Genet failure/error/no-results verdict or a nonzero
upstream exit. Both reports retain their own scoring rules.

For generated tests the upstream selection uses the manifest's runnable URLs.
For accessibility mapping, upstream's Python fixtures inspect the operating
system on the runner machine. Run those tests beside the browser to exercise
native accessibility APIs. A harness-level `OK` can have zero applicable
assertions.
