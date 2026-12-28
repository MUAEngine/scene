<!--
  SPDX-License-Identifier: MIT
  Copyright (c) 2026 Maifee Ul Asad
-->

# MUA Engine — scene

> Author: **Maifee Ul Asad** · License: **MIT**

A transform hierarchy, and the pass that flattens it.

---

## The one decision this repository exists to make

A hierarchy is an **authoring and animation** structure. A gun is attached to a
hand; a rigid segmented character — which is what a 1990s arcade shooter's
enemies are made of — is a torso with limbs hanging off it. None of that
survives being baked into vertices.

A renderer wants none of it. It wants a flat list of *draw this mesh with this
matrix*.

So both exist, and the boundary between them is a **lowering pass**:

```text
Scene      tree, edited and animated
  →  lower()     once per frame
SceneIr    flat arrays, no parents, world matrices
  →  renderer
```

This is [Mitsuba 3's `SceneIR`](https://github.com/MUAEngine/study/blob/main/teardowns/mitsuba3.md)
arrangement, read at source level and adopted deliberately. Their four
acceleration backends consume a lowered description and **none of them walks the
scene**. Reading that is also what identified the bug it fixes: `mua-assets` was
flattening glTF hierarchies *at import*, which is the same operation at the
wrong time.

## This is not an ECS

[`mua-core`](https://github.com/MUAEngine/core)'s archetype world is where
per-entity *behaviour* data lives, and it is deliberately flat and parentless
because that is what makes it fast. This is the small, pointer-chasing,
human-facing structure next to it — a few thousand nodes a person arranges, not
a million a system iterates.

Confusing the two is how engines end up with a transform component that every
system has to resolve through three levels of indirection.

## Decisions

| Decision | Why |
|----------|-----|
| Transforms are **TRS**, not matrices | A matrix is what the GPU wants and the wrong thing to *edit*: scale and rotation are entangled, and decomposing to change one is lossy once shear appears. Animation has the same problem — interpolating two matrices is not interpolating two poses |
| Composition goes **through matrices** | A parent's non-uniform scale and a child's rotation do not produce a TRS at all; they produce shear. Composing TRS directly would silently discard it |
| `from_matrix` uses **Shepperd's method** | The naive quaternion-from-matrix formula divides by `sqrt(1 + trace)`, which collapses at 180° — a case that turns up the moment something faces backwards |
| Nodes live in a **slot array** with generational handles | Contiguous storage, `Copy` handles, and removal that is bookkeeping rather than a cascade of drops |
| `remove` takes the **whole subtree** | Orphaning leaves a node whose parent is gone, which every later walk has to defend against |
| `reparent` **refuses cycles** | Not a wrong picture — an infinite walk in every pass that touches the scene, and the editor's drag-and-drop will try it on day one |
| Lowering is **one downward pass** | Each node is one multiply against an already-computed parent rather than a walk up the chain: `O(n)` instead of `O(n·d)` |
| `SceneIr` **reuses its storage** | This runs sixty times a second, and a renderer that allocates per frame is a renderer with a stutter |
| Every item carries a **normal matrix** | The inverse transpose of the upper 3×3, which stops being the transform the moment a node has non-uniform scale. Using the transform tilts normals the wrong way, which reads as broken lighting rather than broken geometry |
| Every item carries its **`NodeId`** | So a click on a pixel traces back to a thing a person can select. The editor needs this and nothing else can supply it later |
| Depth-first order is **stable** | An outliner that reorders itself between frames is unusable, and anything built from a scene walk must be reproducible (NFR-06) |

## Importing

```rust
let asset = mua_assets::gltf::load("models/car.gltf")?;
let imported = mua_scene::from_asset_scene(&asset);

let mut ir = SceneIr::new();
ir.lower(&imported.scene);       // once per frame
for item in ir.items() { /* draw */ }
```

Two things a file can do that a naive import does not survive, each with a
test: **a child listed before its parent** — glTF requires no order, and a
depth-first import that assumed otherwise would place children at the origin —
and **a cycle**, which nothing validates and which would never terminate.

A node no root reaches is imported as a root rather than dropped: losing
geometry silently is worse than placing it where the problem is visible.

## The scene file, and why it is a pipeline

```text
parse       text → Document       unresolved references, line numbers kept
transform   Document → Document   version upgrade, reference resolution
instantiate Document → Scene      live objects

write       Document → text       ← the editor's save path
```

A loader that goes straight from text to live objects **can only load**. Keeping
a `Document` in the middle is one decision that buys four things:

| | |
|---|---|
| **The editor saves by writing the `Document` back out** | An editor that reconstructs a file from live objects has already lost what a file needs: ordering, which values were defaulted, the names of things it resolved |
| **Version upgrade is a stage** | Not a special case bolted on at the first breaking change. The next one is a `match` arm, not a parser rewrite |
| **Errors name the line** | The `Document` carries one per node, so a failure two stages later still says where |
| **A reference is a type** | `Reference::Unresolved(name)` until the resolve stage, so reading an index too early is a compile error rather than a silent `None` — and a tool can load a file whose references are broken *in order to fix them* |

This is [Mitsuba 3's pipeline](https://github.com/MUAEngine/study/blob/main/teardowns/mitsuba3.md),
which replaced a direct XML reader with exactly this shape over four years of
hindsight. Taking the hindsight for free is the point of reading other people's
code.

```json
{
  "version": 1,
  "models": [ { "name": "crate", "path": "models/crate.glb" } ],
  "nodes": [
    { "name": "room" },
    { "name": "table", "parent": 0, "translation": [1.0, 0.0, -2.0], "model": "crate" }
  ]
}
```

**JSON**, because the engine already has a strict reader that carries line
numbers and a second format would be a second parser to keep correct. The cost
is real: **no comments**, so a scene file cannot be annotated. When hand-editing
matters more than it does today only `parse` and `write` change — which is
another thing the pipeline buys.

**Nodes are a flat list.** Each one names its parent by index; nothing nests.
That is the first thing a person gets wrong — I wrote a nested `"children"`
array myself while testing the editor — so an unknown key is now a **parse
error naming the line**, and `children` is answered specifically rather than
generically. Silently ignoring it produced a one-node scene with no complaint
and the rest of the subtree simply gone.

Details that each have a test: children are **derived from parents** rather than
read, so the two cannot disagree; nodes may be listed in any order, because a
hand-edited file will not be sorted; writing is **deterministic** and omits
defaults, so a version-control diff means something; and twenty save/load cycles
do not drift a rotation, because a scene that rotates on its own over a week of
editing is the bug that format nearly had.

## What is not here yet

- **No animation.** The hierarchy is the thing animation drives; sampling glTF's
  channels into it is the next piece.
- **No culling, no sorting, no instancing.** The IR is the place for all three,
  and the profiler decides when.

## Related

- [assets](https://github.com/MUAEngine/assets) — importing, which now keeps hierarchies
- [core](https://github.com/MUAEngine/core) — math, ECS, profiler
- [render](https://github.com/MUAEngine/render) — what consumes the IR
- [study](https://github.com/MUAEngine/study/blob/main/teardowns/mitsuba3.md) — the teardown behind this design
