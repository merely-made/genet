# Multicolumn column rules

**Status 2026-12-02** Landed.

## Done-conditions

- The live layout forms columns for ordinary horizontal inline flow and balances its line boxes between them. The used geometry reaches the retained fragment tree and line placement.
- Livery parses the rule shorthand and longhands. Paint centers the rule between occupied columns and uses the existing groove shading.
- The upstream groove rule fixture matches its reference in shared Livery and through Bole and Vano.

## Findings

- 2026-12-02. The baseline paints the two lines in one 100 px stripe. The reference balances the content into columns and shows two matching 50 px stripes. Buckram's live adapter records a typed multicolumn deferral, and Livery has no rule declarations.
- 2026-12-02. Buckram's tracks own the used widths and source line offsets. The container fragment owns their ordered context. Livery reads that context between painting the container border and its scrolled contents.
- The [K6 plan](../docs/2026-08-15_buckram_k6_fragmentation_execution_plan.md) still tracks ordinary block continuation, spanners, nested and orthogonal formatting, and fragmentation-aware retained subtree replacement.

## Decisions

- **multicolumn_rule D1**, 2026-12-02. “Implement K6 layout and rule painting (Recommended).” This applies the layout and paint ownership in the existing K6 plan and authorizes the required live column layout alongside rule paint.

## Progress

- 2026-12-02. Reproduced the groove fixture failure and identified the missing layout and style inputs.
- 2026-12-02. The shared XHTML reftest matches and the scripted fixture passes on Bole and Vano. The local multicolumn comparison has 92 pixel matches, up from 66, with no prior match lost. The corpus still carries its existing external reference-verification status.
