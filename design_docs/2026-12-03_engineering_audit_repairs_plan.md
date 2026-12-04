# Genet engineering audit repairs

**Status** In progress, 2026-12-03.

## Decisions and done-conditions

| Area | Maintainer decision and acceptance |
| --- | --- |
| Windows presentation | Keep the consumer-visible fence. Copy to the current DXGI buffer and signal a real D3D12 fence after submission. A consumer waiting for the advertised value must observe the copy. Reuse or retire command allocators, source textures and resized buffers only after completion. Exercise alternating buffers, delayed completion, resize and failure. |
| Wayland presentation | Expose both buffers in use as retryable pending. Pelt in Graphshell must keep the window responsive, dispatch releases and retry the latest frame. Observe presentation after a release and shutdown while both buffers are held. |
| DOM character data | Preserve lone UTF-16 units in DOM storage and script APIs. Layout and Fleece consume an explicit scalar projection. Exercise Bole and Vano on both unmatched halves, split, join, replacement, range offsets and scalar projection. |
| RTL layout | Wrapped RTL lines and their references must agree under authored WPT thresholds. Check the wrapped lines, final line and LTR controls. |
| Web platform tests | Evaluate authored direct references and their thresholds for Genet’s canonical verdict. Report GPU tolerance and upstream executor discrepancies separately. Use the same pinned upstream WPT input for Genet and upstream wptrunner. Ortet implements standard WebDriver commands for external clients and upstream’s existing executors. Publish the actual upstream run beside the Genet report, retaining crashes, timeouts, skips, missing rows and divergences. Keep the Servo-derived snapshot available to replay old results. |
| Strings and fragment markup | Preserve exact units through JavaScript-supplied fragment markup, including text and attribute values. Network documents retain their byte-decoding path. Fix short-string concatenation in the Vano supplier and verify it through Genet. |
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
