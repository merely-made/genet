# Genet engineering audit repairs

**Status** Repairs landed and published dependencies verified, 2026-12-04.

## Decisions and done-conditions

| Area | Maintainer decision and acceptance |
| --- | --- |
| Windows presentation | Keep the consumer-visible fence. Copy to the current DXGI buffer and signal a real D3D12 fence after submission. A consumer waiting for the advertised value must observe the copy. Reuse or retire command allocators, source textures and resized buffers only after completion. Exercise alternating buffers, delayed completion, resize and failure. |
| Wayland presentation | Expose both buffers in use as retryable pending. Pelt in Graphshell must keep the window responsive, dispatch releases and retry the latest frame. Observe presentation after a release and shutdown while both buffers are held. |
| DOM character data | Preserve lone UTF-16 units in DOM storage and script APIs. Layout and Fleece consume an explicit scalar projection. Exercise Bole and Vano on both unmatched halves, split, join, replacement, range offsets and scalar projection. |
| RTL layout | Wrapped RTL lines and their references must agree under authored WPT thresholds. Check the wrapped lines, final line and LTR controls. |
| Multicolumn glyph position | Repair the coordinate discrepancy in Livery and verify the full Linux runner suite. On the original Genet revision and the registry shader build, `multicol-breaking-001.html` places the second K one representable float apart in equivalent layouts. The regression must preserve the authored comparison. |
| Glyph coverage | Trace and repair nondeterministic coverage in the Vello supplier. Repeated draws of one immutable scene must produce identical pixels. Keep the same-texture reread and instruction-hidden controls, and repeat the authored WPT through both engines. Publish `netrender-vello-shaders` 0.12.1 after the candidate passes and verify Genet consumes the registry package. |
| Vello scene storage | Size the shared draw-metadata and binning buffer before recording a frame. Return a renderer error when the required size exceeds the device's usable limit. Verify the supplier and its Genet consumer, publish `netrender-vello-encoding` and `netrender-vello` 0.12.2, and repeat the consumer tests with the registry packages. |
| Web platform tests | Evaluate authored direct references and their thresholds for Genet’s canonical verdict. Report GPU tolerance and upstream executor discrepancies separately. Use the same pinned upstream WPT input for Genet and upstream wptrunner. Ortet implements standard WebDriver commands for external clients and upstream’s existing executors. Publish the actual upstream run beside the Genet report, retaining crashes, timeouts, skips, missing rows and divergences. Keep the Servo-derived snapshot available to replay old results. |
| Strings and fragment markup | Preserve exact UTF-16 units in text, element names, attribute names and values parsed from JavaScript-supplied fragments. DOM lookup, cloning and serialization preserve name identity. Layout receives a scalar projection, and CSS selectors follow CSS input preprocessing. Network documents use their existing byte decoder. Fix short-string concatenation in Vano and verify its Genet consumer. |
| Browser mount and input | Preserve callers that discard the startup result. Release listeners and renderer ownership on canvas removal or explicit disposal. A late frame or navigation cannot update a replacement mount. Wheel pixels are CSS pixels, lines default to 16 configurable logical pixels, and pages use the viewport on the corresponding axis. |
| GPU recovery | A lost browser surface must rebind. A lost device needs a replacement and a fresh surface while the document stays live. Native Ortet must keep the document and canvas, dispatch WebGL context loss, honor cancellation and restore eligible contexts with fresh resources. Verify stale work is rejected. |
| Cue identity | The Genet adapter in wgpu-cue reports unknown while the linked engine exposes no version. Check the capability report received by the host. |

## Findings

- 2026-12-03. The audit of `5a81bc2a4401` found three distinct Windows ownership failures in the compositor and a blocking Wayland path. Graphshell’s Pelt smoke receiver assumed every observed submission handed a buffer to the display.
- 2026-12-03. The reftest runner in `ports/genet-wpt` could credit a 1,600-pixel rectangular mismatch at 800 × 600. The Servo-derived corpus already contains 377 multi-reference variants. Choosing a new corpus alone cannot correct reference evaluation.
- 2026-12-03. Both script engines exposed the same six DOM editing failures. The independent RTL reference disagreed on wrapped lines while the final line matched.
- 2026-12-03. `ports/ortet/src/web.rs` forgot DOM listener closures and retained the host through the window resize listener. Its wheel handler divided every mode by device scale. Native Ortet refused recovery while a WebGL context was live.

## Progress

- 2026-12-03. Recorded the maintainer’s decisions and assigned the compositor, document and WPT repairs to independent checkouts. Platform acceptance remains open until exercised.
- 2026-12-03. The Genet WPT runner now evaluates all direct references, checks their individual fuzzy ranges and skips unsupported script-dependent reftests. The six original controls yield two passes, three failures and one skip. The 1,600-pixel mismatch fails the canonical comparison. A mixed-fuzzy control also demonstrates a different result from the pinned upstream executor using the same PNGs.
- 2026-12-03. Cue now reports an unknown Genet version in `wgpu-cue` at `fcf71a9`. Both physical Metal retained tests passed with the shipped resolution and with current suppliers.
- 2026-12-04. Win32 tests exercised alternating DXGI buffers, resize, allocator retirement and an independent wait for the advertised D3D12 fence. A physical Wayland run held both releases, observed pending for master and child, then completed 16 presentations. The earlier Pelt receiver exited on that control.
- 2026-12-04. On Windows Chrome, raw Ortet rebound the same canvas after device loss, rendering 28,800 document-colored pixels before and after replacement. Explicit disposal and removal stopped input, including for callers that discarded the mount handle. At device scale 2 the wheel fixture measured scroll positions 100, 92, 76, 52 and 67 for pixel, default-line, custom-line and page input.
- 2026-12-04. On the pinned upstream corpus, generic wptrunner drove native Ortet on Wayland and independently reproduced the original RTL pixel mismatch and six failing CharacterData assertions. That run also exposed a window resize discrepancy during screenshot capture.
- 2026-12-04. The original Windows RTL fixture differed by 7,450 pixels with a maximum channel difference of 255. After the line-layout repair, the residual on AMD Vulkan occurs in instruction glyphs. With the exact same translated scene, 23 of 31 redraws differed by one channel level. All 32 rereads of a single texture matched, and all 31 comparisons with the instruction hidden matched. The supplier investigation covers the Classic Vello area-coverage shader shipped in `netrender-vello-shaders` 0.12.0.
- 2026-12-04. On Windows the corrected RTL case matched exactly in three 800 × 600 captures. Bole and Vano passed all eight official CharacterData assertions on the published Vano fix. Both engines also passed native WebGL recovery through an actual GPU device replacement on Wayland, kept the original canvas and script state, rejected the old buffer and opened a second document on the replacement device.
- 2026-12-04. With the staged 0.12.1 shader, all 93 same-scene redraw comparisons were identical on AMD Vulkan. On the pinned WPT checkout, both upstream runs passed the RTL reftest at 800 × 600 and all eight DOM assertions. The individual Bole and Vano reports preserve each upstream observation.

## Published results

Genet consumed `netrender-vello-shaders` 0.12.1 from crates.io, checksum `2286fedaf8eb6eb6ff52461a91d925de04722d5cbf860b0d74222a4240f103d1`. The packaged shader matches Vello commit `a43e23d50046`. The old shader differed in 62 of 93 frozen-scene comparisons. On the registry build, all 31 redraws matched the first render and all 32 rereads of one texture matched. [Shader release](https://crates.io/crates/netrender-vello-shaders/0.12.1)

The canonical and external tests used upstream WPT `4683b81f7b1e85c7ce7505ee5ff420417abe6bca`. The manifest SHA-256 was `0db9101ae94b5acb6ed7d9de470ea03c205680622ed17a32431253a221a2359d`. The external driver used upstream's WebDriver executors and a native Fedora 45 Wayland window. Its reports identify the browser host and preserve each subtest.

| Test | Authored Genet result | Upstream Ortet result |
| --- | --- | --- |
| `dom/nodes/CharacterData-surrogates.html` | Bole 8/8, Vano 8/8 | Bole OK with 8/8 assertions, Vano OK with 8/8 assertions |
| `css/css-text/text-align/text-align-end-005.html` | Exact match at 800 × 600 | Bole PASS, Vano PASS |

A separate single-file comparison of CharacterData on the same encoding and renderer release recorded Bole CRASH before the first assertion. The native process panicked in Classic Vello's encoding configuration after WebDriver logged window restoration. Its decision to grow storage came after subtracting the scene's required metadata from the initial buffer size. The requested metadata length and the scene being painted were not captured. The authored runner on that input still reported 8/8. Vano's single-file comparison reported 8/8 in both executors.

The external product also ran a generated Test262 URL, a CSS crashtest and both Classic WebDriver status assertions. The ARIA mapping harness completed with zero applicable assertions when its Python inspector ran on Windows against the Linux browser. These observations cover the selected cases. Corpus-wide conformance and native assistive-technology behavior require their own observations.

The Windows hosted-server test started the pinned WPT server twice on the same four private ports. It accepted the configured primary origin when the secondary listener announced first and released all four ports after teardown. The invalid-config, missing-config and unreachable-primary controls returned the corresponding errors. The Graphshell receiver repair is on `main` at `c1787536`, Vano's string repair at `64c0e663` and Cue's version correction at `fcf71a9`.

At 200% Windows display scaling, both Ortet engines reported a 400 × 280 CSS viewport and supplied an 800 × 560 physical screenshot. Three separate geometry readings cover the native outer bounds, the content viewport and the captured image.

The full Linux runner found a separate multicolumn defect on both the original and repaired revisions. Livery combined a glyph's local position and its subtree offsets in different orders. For the second K in `multicol-breaking-001.html`, the two layouts differed by one representable float. Livery now applies the final origin when emitting text. All five glyph positions agree. The 24 differing pixels fell to zero, and the RTL control continued to match exactly. The runner kept the historical reference-unverified designation for the multicolumn case. [Genet change](https://github.com/merely-made/genet/commit/d81966af8a0b48ed8345e3ec0f991a0ae12d2848)

After that change, the Linux WPT binary had 111 passing tests and three ignored. Both active integration tests passed, and the opt-in GPU scoring test passed when enabled. The full Livery package had 929 passes and six ignored.

Classic Vello now reserves separate space for mandatory per-draw metadata and dynamic binning within one physical buffer. The checked renderer returns the required word count and device binding limit when the mandatory portion exceeds capacity. The existing low-level method still supplies a valid fresh output for callers using its infallible interface. With the two 0.12.2 candidate packages, upstream WPT observed both layout reftests pass and CharacterData pass 8/8 on each engine. The published encoding and renderer archives each matched all 20 checked source files and the normalized manifest from the staged package. The renderer requires encoding 0.12.2 and retains shader 0.12.1. [Supplier change](https://github.com/mark-ik/vello/commit/e3c7fa3c2e11be4f86a535bbe8be651e9cb9bd1b) · [Encoding release](https://crates.io/crates/netrender-vello-encoding/0.12.2) · [Renderer release](https://crates.io/crates/netrender-vello/0.12.2)

With the published encoding and renderer, the Windows Genet runner and upstream WPT driving Ortet on Fedora Wayland repeated three files on each engine. Each executor passed all eight CharacterData assertions on Bole and Vano. Both reftests passed in all four engine/executor combinations. Genet retained its historical `reference-unverified` label for the multicolumn reference. Upstream independently returned PASS for that case on both engines. The full Linux `genet-wpt` package again passed 111 binary and two integration tests, with four tests ignored by default.
