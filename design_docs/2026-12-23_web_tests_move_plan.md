# Web tests move to paredros

**Status (2026-12-24): landed.** Genet and Mere read the tests from
[`paredros`](https://github.com/merely-made/paredros), and Genet no longer holds
them. What is left is under [Open](#open).

## Outcome

A new Genet commit stops holding up every other cargo build on a machine. Cargo's
copy of it holds about 3,500 files instead of 188,700, because the web tests live
in `paredros`, cloned beside Genet. The runner, the tests, the scripts and the
docs read them there.

## Decisions

- **D1. The tests get a repository shared beyond Genet (Mark, 2026-12-23).** Asked
  whether they should go to their own repository, a branch of Genet, Servo at a
  fixed commit, or a submodule, Mark answered: "If a repo could centralize other
  standards testing beyond genet's ambit, then i'd say a repo is ok. If not, a
  branch off genet is sufficient". The condition holds. Vano and Bole run
  test262, Mere reads five W3C suites, and Knot editor, Didgeridoo and Retinue
  answer to outside tests too, each keeping its own copy. Outcome: *new*.
  Links: area testing · summary outside standards tests live in one repository shared by the projects that run them
- **D2. It is called `paredros` and is public (Mark, 2026-12-23).** Mark asked
  "Have a name claimed we could reuse, or promote to take over this?" and picked
  the one claimed name left idle, over `standards-tests` and `conformance-tests`.
  Outcome: *new*.
  Links: area testing · draws on web-tests-move D1 · summary the shared standards test repository is merely-made/paredros
- **D3. Mere's W3C suites go in at the same time (Mark, 2026-12-23).** Offered web
  tests only, Mark chose "Add Mere's W3C suites": the four with a clear licence,
  `rdf-tests`, `json-ld-api`, `rdf-canon` and `data-shapes`. Outcome: *new*.
  Links: area testing · draws on web-tests-move D1 · summary paredros starts with the web tests and four W3C suites
- **D4. Each run records the tests it used (Mark, 2026-12-23).** Offered a file in
  Genet naming the expected commit, Mark chose "Each run records it". Genet uses
  the tests on paredros's `main`, and every run prints and saves their commit.
  Outcome: *new*.
  Links: area testing · draws on web-tests-move D2 · summary Genet pins no tests commit; each run prints and saves the one it used
- **D5. The four readings below stand (Mark, 2026-12-24).** The plan needed four
  choices that Mark had not made. Offered to take the 21,820 files that Genet does not
  read out of paredros, he chose "All four stand". Outcome: *new*.
  Links: area testing · draws on web-tests-move D1 · summary the move's four readings are rulings, and paredros keeps the web test files Genet does not read
- **D6. paredros takes every suite that states a licence (Mark, 2026-12-24).** Since D3
  Mere had started reading four more suites from plain clones. Mark chose "Every
  licensed one" over all of them and over the first four alone. RDFa and JSON-LD
  framing went in the same day, and ShEx and the signature suites follow once Mere runs
  them. Microdata and OWL 2 state no licence and stay in `Code/crates`. Outcome:
  *refines* D3.
  Links: area testing · amends web-tests-move D3 · summary a suite goes into paredros when it states a licence

### The four readings

1. **What stays in Genet.** Files that code embeds, or that an ordinary unit test
   reads one at a time, are copied to `tests/fixtures/wpt/`, at the path they have
   under `wpt/` in paredros. Ordinary builds and unit tests then need no second
   repository.
2. **Where Genet looks.** `--tests-root`, then `GENET_WPT_TESTS_ROOT`, then
   `paredros/wpt/tests` beside Genet's main checkout. A worktree finds the main
   checkout through its `.git` file, so every worktree on a machine shares one
   copy of the tests.
3. **A missing copy is an error.** The message gives the clone command. No test
   passes because the files it reads are absent.
4. **Everything moves unchanged**, including the parts Genet reads nothing from:
   the `.ini` expectations, `mozilla/` and `webgpu/`.

## Phases

### P1: paredros exists

Done when paredros's `wpt` folder is the same Git tree as Genet's `tests/wpt`, its
W3C folders are the same trees as the upstream commits Mere reads, `suites.toml`
names each source, commit and licence, and O-PC and T-PC each have a clone beside
Genet.

### P2: Genet reads paredros

- One small unpublished support crate holds the lookup of reading 2, the error of
  reading 3 and the commit lookup of D4. The runner, `livery`,
  `script-runtime-api` and `idl-interface-table` use it.
- The runner prints the tests' folder and commit when it starts, and saves the
  commit beside `manifest_sha256` and `runner_sha256` in its results files and
  conformance reports.
- `tests/fixtures/wpt/` holds the files of reading 1, stored byte for byte.
- `tests/wpt` is gone, and every script, config file and active doc that named it
  names paredros or the fixtures. Archived docs and receipts keep their wording.

Done when no build, test, script or active doc needs `tests/wpt`, the workspace
builds, and the affected crates' tests pass on Windows and Linux with the same
counts as before.

### P3: Mere reads paredros

Mere's W3C tests find the four suites in paredros. The OWL cases carry no licence
statement, so they stay where they are.

Done when Mere's W3C tests give the same counts as before from paredros, or any
difference is traced to the line endings below.

### P4: landed and measured

Done when:

- P2 is on Genet's `main` as one push, after the sessions that push to Genet or
  run its web tests have been told;
- the runner finds the tests on O-PC and T-PC, and a sample of folders gives the
  pass counts it gave before the move;
- cargo's checkout of the new commit is measured on both machines.

## Findings

- **2026-12-23. The tests are nearly all of Genet's files.** 185,250 of 188,537.
  They are Servo's `tests/wpt` at `ee0cf303f3bb`, less 43 files, and the Web
  Platform Tests in it are upstream's `2d7b941458f9`. `suites.toml` in paredros
  has the details.
- **2026-12-23. Cargo holds its package lock while it writes them.** Twelve real
  checkouts on O-PC took 8 to 25 minutes each, and T-PC took 28 to 37 seconds. A
  copy of the same commit without `tests/wpt` took 23 to 27 seconds on O-PC and 2
  on T-PC. The [receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-23_web_tests_move_plan_receipts.md)
  have each one.
- **2026-12-23. No project that cargo depends on by Git may hold a large suite.**
  Cargo copies every file of the repository for each new commit, so putting the
  tests in any of the family's other repositories would only move the wait. Cargo
  skips a submodule marked `update = none`, but every worktree then needs its own
  copy, and Git refuses to remove such a worktree without force.
- **2026-12-23. Windows clones changed the W3C files' line endings.** The clones
  Mere reads on O-PC were written with CRLF in about 8,700 files that upstream
  stores with LF. Paredros writes upstream's bytes on every machine.
- **2026-12-24. The line endings changed no count, but the old path did.** Mere's
  old default path to its suites had `..` in it, and the harness builds each test's
  address from that path, so 23 of the 414 RDF 1.1 evaluation tests failed. They
  pass from paredros, and from the old clones too when the path has no `..`.
- **2026-12-23. `script-runtime-api` had two tests that passed when
  `testharness.js` was missing** (`components/script-runtime-api/lib.rs`). They now
  embed the fixture. No other Genet test skips for a missing test file.
- **2026-12-24. Genet embeds or reads singly 90 of the files**, 2 MB in all: fonts,
  the harness, WebGL conformance helpers and 48 pages. The runner, the
  CSS range test in `livery` and the interface table in `script-runtime-api` read
  whole folders, so they need paredros.
- **2026-12-24. The scripts find paredros the same way** through
  `support/web-tests/web_tests.py`: the WebGL census, the WebRTC restart gate and the
  CSS2 ledger. The headed WebGL references read the folder that `prepare` wrote to
  `aliases.txt`.

- **2026-12-24. Cargo's checkout is short now.** For the last commit with the tests
  cargo held its lock on T-PC for 118 seconds, for the first one without them 4. On
  O-PC, with every processor busy, the last checkout with the tests took 32.5
  minutes and the next push after the move 43 seconds.

## Open

- `README.md` still counts the web tests among Genet's files and gives the runner's
  command without naming paredros.
- The line-ceiling hook in `.pre-commit-config.yaml` leaves out `tests/wpt`, not
  `tests/fixtures/wpt`. No copied file is Rust, so nothing fails. The file is older than
  `house hooks`, which most other repositories use. With `--no-decisions --bans .
  --clippy-base --all-targets` that gives the same three checks, takes the folders from
  `line-ceiling.toml`, where they are right, leaves documents out of the convergence
  check, and records and pushes the resolved versions. Not ruled.

## Progress

- 2026-12-23. P1: created `merely-made/paredros`, public, Actions off, at
  `5422607ecd0e`: 194,533 files. Its `wpt` tree is `a6524bab081b`, the same as
  Genet's `tests/wpt`. Cloned beside Genet on T-PC in 60 seconds and on O-PC in 17
  minutes, which each machine pays once.
- 2026-12-23. P1 done. On T-PC one runner scored six folder and command pairs, the
  script tests on both engines, the same from both copies, file by file. A laptop
  sample and a WebGL slice are in the receipts.
- 2026-12-24. P2: Genet reads paredros. The sampled folders give the same result
  for every file on O-PC and T-PC, except one page that takes as long as the
  runner's limit. Only tests, the runner and scripts changed, no library code.
  Every test program that the change edits passes on Windows and Linux.
- 2026-12-24. P3 done with Mere's `939dd0fb9`. Every count is the same but the 23
  above. W3C's microdata and RDFa tests are not in paredros, so on a machine
  without them those two tests now fail instead of passing.
- 2026-12-24. P4: landed as one push, `2159b7ff37e`, 3,531 files.
  Its 285 test programs: 4,058 passed on O-PC and 4,051 on T-PC. Ten worker tests
  missed a time limit of theirs on one busy machine and passed on the other; none
  reads a web test. The runner scores the sample folders as before.
- 2026-12-24. D6: paredros has the RDFa and JSON-LD framing tests, `d077c3f31`, 199,581
  files. With Mere's tests reading them there, all 25 of its published counts are the
  same.
