# Groove border shading

**Status 2026-12-02** Landed.

## Done-conditions

- Netrender lowers the existing `NormalBorder` groove sides to light and dark bands. The top and left have a dark outer band, and the bottom and right reverse that order. Rounded corners, per-side widths and source alpha reach both live and portable paint.
- The upstream default-color groove WPT differs from its solid reference. Bole and Vano both draw the two shades after a live style mutation and preserve the page's text.
- Genet builds against the published Netrender change. The test results distinguish shared pixel rendering from the two script engines.

## Findings

- 2026-12-02. `components/genet-livery/src/paint.rs` already produces groove styles in normal border commands. Netrender's paint-list translator owns the joined side geometry.
- 2026-12-02. The existing runner renders `css/CSS2/borders/groove-default.html` identically to its solid reference before the change. Its separate multicolumn WPT requires column-rule paint, which Genet does not currently emit.
- 2026-12-02. The updated renderer passes the upstream visual check on both scripted engines. The shared CSS2 border sweep has 337 passes across 840 entries, one more than the baseline. The separate CSSOM shorthand tests retain their baseline failures.

## Decisions

- **groove_border D1**, 2026-12-02. “Use Netrender and Genet (Recommended).” This applies the existing boundary between Genet's border commands and Netrender's geometry. Both repositories publish the changes they own.

## Progress

- 2026-12-02. Reproduced the visual failure and confirmed the producer and renderer boundary.
- 2026-12-02. Netrender `2f233d4a4` landed shaded bands and the rounded translucent pixel test. Genet verified that revision through the live document and WPT paths.
