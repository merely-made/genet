# genet-canvas2d

Canvas 2D semantics for Genet, shared by window and worker realms: context
state and its save stack, canvas path construction, clip chains, the `font`
shorthand, text through `genet-fonts`, the recorded command buffer, and the
lowering of each command to netrender surface batches. It links neither a
script engine nor wgpu.
