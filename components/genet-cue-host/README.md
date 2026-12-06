# genet-cue

Genet's retained Livery documents as a [Cue](https://github.com/merely-made/wgpu-cue)
engine. `GenetSurface` implements `webcue::Surface` and `wgpu_cue::Engine`, so a
Cue host drives a Genet document with the same control and presentation loop it
uses for its other engines. `SceneRasterizer` renders each retained Netrender
scene on the host's device with its own private quality state.

Moved from wgpu-cue's `adapters/genet` (formerly `cue-genet`) on 2026-12-05.
