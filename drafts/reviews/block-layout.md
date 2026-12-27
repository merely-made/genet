# Review of block layout and box sizes, 2026-12-26. Check each claim before changing code.
Pages assume the harness body (300px wide, 10px glyphs, viewport 800x600) unless a container is given. Reduced pages: rv2_*.res, cases/rv2_*.txt.
1. STALE LAYOUT after a DOM change inside a kept root (incremental). Removing a node, appending a child or text, setting text keeps the old layout where the re-formatted root keeps its border box at the old containing size (14/200, 13/200, 7/200 random pages).
 - <div class=a style="width:min-content"><div class=n><div class=o>xx</div></div></div>, set text of o to 15 x: kept 20, fresh 150
 - <div class=a style="height:100%"><div class=b></div></div>, append "xxx xx" to b: a kept height 0, fresh 10
 - <div class=i><div class=l style="margin:10px 0 0"></div></div><div class=z style="height:10px"></div>, remove l: i and z kept y=10, fresh 0
 - <div class=o style="float:left">x xx</div><div class=u style="aspect-ratio:4/3"><div class=v style="overflow:auto"></div><div class=w></div></div>, append text to w: v kept (0,0,300), fresh (40,0,260)
 - <div class=t style="float:left"><div class=v style="width:calc(50% - 20px);display:flex">x x xx</div></div>, append a padded child to v: t kept 60, fresh 68
 Cause: genet-livery/src/layout/retained.rs:100-206: only same_retained_root_size (:205, :532) is compared. Margins that escape, intrinsic contribution to ancestors, float interaction, percentage bases never compared. Reached from document/frame.rs reformat_roots, retained_session.rs:341.
2. Abspos box with length/percentage/calc width sized against its parent, not its containing block:
 - position:absolute;width:50% "xxxx xx xxxx xxxxxxx": Genet 150x20, Chromium 400x10
 - relative 600x50 > 100 wide > abspos width:calc(100% - 5px);margin-left:10%: (10,0,95,30) vs (60,0,595,10)
 - percentage margins: position:absolute;margin:5%;width:10px;height:10px: (15,15) vs (40,40)
 Cause: positioned.rs:333 `if has_length && has_plain_limits { return None; }`: never re-formatted at the solved size.
3. min()/max()/clamp() with a percentage flattened to linear in grid items, grid containers, abspos boxes, relative offsets (calc() right):
 - grid item width:min(40px,30%): 90 vs 40; 784px grid clamp(10px,30%,50px): 10 vs 50; max-width:max(100px,80%): 100 vs 240
 - grid item padding:min(4px,10%);margin:max(3px,5%) in 200px grid: (11,11,194,40) vs (18,18,180,8)
 - 200x100 relative, abspos width:min(40px,30%);height:max(10px,50%);left:max(10px,25%);top:min(5px,50%): (10,50,60,10) vs (50,5,40,50)
 - position:relative;left:max(3px,5%) in 200px: 3 vs 10
 - height:max(40px,30%);display:grid under auto-height parent: 40 vs 0
 Cause: sizes exist twice (FlowLength and taffy calc slot), has_nonlinear_lengths read only in sizes.rs:348/:393, basis_use.rs:60; grid/item_box.rs:51,:55, positioning.rs:38-41,:436,:452 use the linear copy. DESIGN FAULT.
4. Auto margins of abspos boxes (container 200x100 relative):
 - left:0;right:0;max-width:100px;margin:auto;height:10px: x 0 vs 50
 - left:0;width:50px;margin-left:auto: 150 vs 0
 - right:0;width:50px;margin:0 auto: 75 vs 150
 - top:0;bottom:0;height:300px;margin:auto;width:10px;left:0: (95,0) vs (0,-100)
 - canvas 100x50 left:10px;right:10px;top:0;bottom:0;margin:auto: (10,0) vs (50,25)
 Cause positioning.rs:344 tests the preferred size non-auto.
5. Abspos nested deeper than 7 gets zero size: 14 nested position:absolute;inset:2px in 200x200: levels 8-14 0x0. transaction.rs:104 POSITIONED_ROUNDS = 8, one whole-page layout per level.
6. PANIC in value parsing: style="width: a€€€€€; height: 10px": livery/src/values/property/layout.rs:211 slices input[..12] at a non-character boundary.
7. Abspos aspect-ratio with insets on the block axis only: left:10px;top:5px;bottom:5px;aspect-ratio:2: 0x0 vs 180x90. positioning.rs:109 always treats block as dependent.
8. Abspos block-axis keywords: left:0;top:0;bottom:0;height:fit-content;width:20px with "xx xx xx": 100 vs 30; top:0;bottom:0;min-height:max-content;height:5px;width:20px: 5 vs 30. near positioning.rs:204.
9. Flex container with percentage or keyword limits:
 - float > flex max-width:calc(30% + 10px) "xx xxxxxxx xx": c 10 vs 96 (css-sizing-3 5.2.1); a block child passes
 - width:10% > flex width:calc(100% - 20px);min-width:max-content;max-width:100% "x x": 10 vs 30
 - automatic minimum of a ratio box skipped when a flex container: aspect-ratio:1/2;display:flex with child height:150%: 600 vs 900; column flex ratio 1 with 325px content: 300 vs 325
 - aspect-ratio:auto 3/2;display:flex with item aspect-ratio:2/1: item 300 vs 400
10. Baseline of a flex item with no line box: display:flex;align-items:baseline > div > div margin:0 0 30px;overflow:hidden ; o: o y 0 vs 30 (css-align-3 9.1 synthesises from the border box)
11. Relative percentage offset of a grid item uses the grid container, not the area: grid-template-columns:fit-content(60px) auto, item position:relative;left:10%: x 30 vs 0
12. Multicol: empty margin:10px;columns:2 then a block: y 10 vs 20 (own margins collapse through); column-span:all outside a multicol makes a formatting context (a y=15,h=0 vs 0,15); empty columns:2 under width:fit-content 0 vs 10 (gap)
13. Smaller: ratio box counts a last child's bottom margin in its automatic minimum height (aspect-ratio:4/3 > aspect-ratio:4/3;margin:0 0 30px: 255 vs 225); min-height:min-content on a box with definite height makes a child's min-height:calc(100% - 5px) 0 vs 19; aspect-ratio:1 > position:relative;top:10%: 0 vs 30
SPEED (debug): 1500 p 816 ms, one inset:1px abspos 1610, eight nested 1890. Nested span depth 50/100/200/400: 44/204/1330/12194 ms, about cubic, layout() alone 0.23 s for 400, so in LiveryDocument::frame after layout. Stack overflow at 1500 nested div, 800-1000 nested inline-blocks with 8 MB stack (layout() alone survives).
SUSPECTED: settle_items/write_item_sizes/stretch_item overwrite stored style sizes while caches key on known size and available space; content-size memo keyed on basis only, REMEMBERED = 4; is_by_ratio 0.01 epsilon; float state cloned per block.
NOT REACHED: quirks, paint/pixels.rs, text/{painting,selection,shaped}.rs, WPT, grid alignment and tracks in depth, controls.rs, stand-in route in replay_session.rs, causes of 9 and 10, half the reduced cols, abs, ratio failures. Random pages agree 189-195/200 mix, wm, blk; cols 139; abs 170; ratio 171.
