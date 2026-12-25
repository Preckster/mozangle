# This repository is a fork of mozangle

This is **not the mozangle project**, and it is **not affiliated with it** or with ANGLE. It is a fork of [`servo/mozangle`](https://github.com/servo/mozangle), kept so that the browser in [`preck-dev/project-sisu`](https://github.com/preck-dev/project-sisu) can depend on a translator of shaders whose work has a limit. If you want mozangle, use mozangle: <https://github.com/servo/mozangle>.

The reasons are in `docs/design/process-broker/1579-bounds-for-the-translation.md` in `preck-dev/project-sisu`.

## Licences

The licence of mozangle and ANGLE applies here unchanged (`LICENSE`). Our own changes are offered under the same licence.

## Branches

- `preck-0.7.1` starts at the tag `v0.7.1`, with our commits on top. Every change comes in a pull request of this repository, merged with a merge commit. The branch only moves forward, so that every commit that the browser has pinned stays reachable.
- A new release of mozangle gets a new branch, cut from that release, with the topics below applied again.

## Our changes

The change to ANGLE is also in `patches/bounded-work.patch`, which `update.py` applies to a new copy of ANGLE. Whoever changes `gfx/angle` writes the patch again: `git diff v0.7.1 -- gfx/angle > patches/bounded-work.patch`.

| Topic | What it does |
| --- | --- |
| `bounded-type-sizes` | The size of a type is computed from the type, not from a list of its elements. All uniforms are added up before they are packed. Long lists of statements are updated in one pass. |
| `counted-work` | `ShBuiltInResources::MaxTranslationWork` limits the steps of one compile, and `ShaderValidator::translation_work` tells them. The limits for the size of a variable hold for parameters too. |

## A new pass or traverser

- What takes long without an allocation or a visit of a node has to be counted by hand: `GetGlobalPoolAllocator()->addWork(steps)`.
- A pass gives the result of `updateTree()` or `validateAST()` back to its caller. Both fail when the limit is exceeded, so an `ASSERT` that they succeed is wrong.
- `stopAtWorkLimit()` is only for a traverser that may miss nodes.
