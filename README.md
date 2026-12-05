# Hardware Development Skill

A small CLI tool and skills for structuring directory and file based hardware design and development projects.

This draft covers personal engineering, DIY electronics, mechanical design and prototyping. Projects stay browsable with ordinary file tools and editable in their native engineering applications. The architecture decisions below are open for discussion.

## Workspace specification

Projects have a root `README.md` and `AGENTS.md`. Create the other root directories as work calls for them. The workspace files and links are sufficient to create, preserve and validate revisions. `hw` works in ordinary directories without Git.

| Path | Contents |
| --- | --- |
| `mechanical/` | Native mechanical designs, assemblies and parts |
| `electrical/` | Native KiCad projects, schematics, boards and supporting design files |
| `firmware/` | Independent firmware Git repositories with their source and build instructions, created when needed |
| `documentation/` | Project planning, requirements, specifications, architecture, assembly instructions and test reports |
| `agent/` | ADRs, working context, task state, tool metadata, raw engineering data, logs, caches and temporary files |

Mechanical and electrical designs use the same revision layout. This example shows folders created for files the design actually uses.

```text
mechanical/mirror-assembly/
├── latest -> versions/v003
├── versions/
│   ├── v001/
│   ├── v002/
│   └── v003/
│       ├── assembly.solidcraft
│       ├── parts/
│       ├── renders/
│       ├── drawings/
│       ├── simulations/
│       └── documentation/
└── variants/
```

- `latest` is a relative symbolic link to the active directory under `versions/`. Routine edits stay in the same version while it is editable. A human can freeze that revision in place when it is ready to preserve. Freezing makes the revision read-only, and `latest` continues pointing to it.
- To resume work on a frozen design, a human explicitly starts a new revision. `hw` clones the frozen revision into the next writable version, then advances `latest`. A human can also choose to start a new revision while the current one is editable, which freezes the outgoing revision. Agents may run these operations at the human's direction. Saving or editing a file never creates a revision.
- When a revision is frozen, record a content fingerprint under `agent/`. `hw validate` compares the frozen tree with that record and reports missing records or changed, added, or removed files. Compare workspace-relative paths, file bytes and symbolic link targets so the same revision can be verified after moving or restoring the workspace.
- Each variant is a design under `variants/<name>/` with its own relative `latest` link and `versions/` directory. Variants coexist with the primary design and can be edited, frozen and pinned independently.
- Shared components can have their own revisions. A frozen design references explicit, frozen component versions, including any transitive workspace dependencies needed to open it. An editable design can use components still in development. Before freezing the design, freeze the revisions it depends on and verify its pinned references. Verify how each supported authoring application resolves paths from `latest` and from the physical revision directory.
- Keep native engineering files and current deliverables together. Depending on the design, deliverables include renders, drawings, simulation reports, charts, manufacturing outputs and design documentation. Use stable filenames and replace regenerated equivalents. Invalidate or remove generated deliverables when their sources change.
- Keep raw simulation output and other working artifacts under `agent/`. Retain raw data needed to reproduce results. Put readable simulation reports with the design and include assumptions, units, boundary conditions, results, conclusions and visualizations where helpful.

## CLI and skills

The initial Python CLI should use the standard library where practical.

```bash
hw init my-project
hw design new mechanical mirror-assembly
hw version freeze mechanical/mirror-assembly
hw version new mechanical/mirror-assembly
hw variant new mechanical/mirror-assembly short-arm
hw status
hw validate
hw clean --dry-run
hw archive mechanical/mirror-assembly
hw export /path/to/my-project.zip
hw restore /path/to/extracted-bundle
```

`hw-workspace` comes first. `hw-mechanical`, `hw-electrical`, `hw-validation` and `hw-documentation` follow once the workspace workflow has been tested with real designs. Each skill follows this specification and is independently usable. The project has no database, web application, required MCP service, or enterprise lifecycle system.

## Dependency verification

Keep a small record under `agent/` for each revision that uses shared components. Record the pinned, workspace-relative targets. The native design is the source for what it actually references. `hw-workspace` must instruct agents to inspect the native references, update the record in the same task as the design edit, and run `hw validate` before marking the task complete.

Validation must flag missing, stale, and broken dependency records. An edit that leaves the record out of sync must invalidate the previous check. When references need to be inspected in the native application, refresh the record only after that inspection.

**Proposed freshness check.** Store a fingerprint of the native source files that were checked. If a checked file changes or the source file set changes, ask the agent to recheck the native references before refreshing the fingerprint. A design with dependency-bearing native files and no shared components can record an empty dependency list so validation can distinguish a checked design from one that still needs a check.

## Firmware

Firmware uses Git for its own development history. Mechanical and electrical designs use `hw` filesystem revisions. One firmware repository can serve several electrical designs or revisions.

A board revision that declares a firmware dependency can freeze once it has an explicit, locally verifiable firmware commit. Record the repository's workspace-relative path and the full Git commit ID in the board's frozen revision metadata under `agent/`. A board without a firmware dependency can freeze on its own. An editable board can declare a firmware dependency before its commit is chosen.

`hw status` shows the pinned commit, and `hw validate` checks that the commit exists in the named repository and that the pin agrees with the frozen revision record. Advancing a firmware branch leaves the pin intact. The CLI uses local Git queries for verification. The firmware repository keeps its own working tree and history.

## Renders and drawings

Renders are the primary review surface during mechanical iteration. After a successful part or assembly edit, the agent refreshes the affected preview views in the same task and makes the new images available for review. Use stable filenames such as `renders/preview-iso.png` and `renders/preview-front.png` so successive iterations can be compared from the same camera angles.

- Track generated outputs and their input fingerprints under `agent/`. When inputs change, remove the stale managed render from the editable revision and generate its replacement in a staging directory under `agent/`. Publish the completed image at the same filename after verifying that its inputs are still current.
- A render failure leaves the image missing and the failure visible in validation. Cleanup targets registered generated files in the editable revision. A dry run lists the exact candidates. Frozen revisions and human-authored files are preserved.
- When a human asks to finish a mechanical design, the agent prepares dimensioned drawings in `drawings/` and Blender EEVEE product shots in `renders/`. Keep the revision editable during review so the human can iterate on dimensions, camera angles, materials and lighting. The human can defer either deliverable. Record the pending work under `agent/` and carry it into the continuation handoff.
- Use the finished geometry, materials that represent the intended part, and lighting and camera angles that show its form and details. Put Blender scenes, lighting setups, source assets used for rendering and intermediate geometry exports under `agent/`. The rendered images are the deliverables. Freezing remains a separate, explicit decision.
- SolidCraft documents drawing-sheet exports through `drawing.export`, including vector PDF. Verify drawing automation in the installed build and inspect the resulting dimensions and sheet before publishing it. [SolidCraft command reference](https://docs.solidcraft.io/reference/commands.html)

## Target development environment

Codex, SolidCraft, KiCad and Blender run on a headless development box. The review outputs should be directly readable from a laptop or mobile device. Verify headless SolidCraft preview and drawing export, KiCad file and manufacturing workflows, and Blender EEVEE on the actual Blender build, GPU and driver combination. EEVEE uses the GPU for rendering. [Blender EEVEE limitations](https://docs.blender.org/manual/en/latest/render/eevee/limitations/limitations.html)

The validation workflow should accommodate SPICE, CFD and FEM tools as needed. Keep solver working files and reproducibility data under `agent/` and publish readable results and charts relevant to the design.

## Portable project export and restore

Run `hw export` from the workspace to write a continuation ZIP to a chosen local path. Copy the completed file to Proton Drive, an external disk or another storage location. Export is separate from changing a design's lifecycle with `hw archive`.

- Package the engineering workspace, current and frozen revisions, variants, documentation, dependency and integrity records, and agent files needed to continue or reproduce work. Include project-owned render inputs, retained solver data and firmware history, including pinned commits and in-progress working files. Leave out disposable logs and caches, host credentials and secret values. Report missing data needed for continuation.
- Put a `RESTORE.md` at the bundle root. It tells a human or Codex how to get a compatible `hw` version, restore the project, check and install missing tools, and find the current task and deferred work. Record the project toolchain with tool versions, installation sources, project-owned configuration, and relevant host requirements such as the graphics stack for EEVEE. Document credentials that must be supplied separately by name where needed.
- Restore verifies the export manifest, recreates relative symbolic links and read-only state for frozen revisions, and runs workspace validation. Record link targets in the manifest so restore can rebuild them when a ZIP extractor does not preserve links. Restore into a new workspace and report remaining manual setup or unavailable tools. Codex can then resume from the restored project and its recorded task state.
- A continuation request can start with, “Restore this project for continuation,” from the extracted bundle. The restore guide should work on a fresh machine where the project tools have yet to be installed.

## Architecture interview

| Decision | Question to resolve |
| --- | --- |
| Variants and shared components | Where do shared components live, do variants start as copies, and how should a variant preserve relative native references after moving to a deeper path? |
| Deferred deliverables | If a human freezes a revision with drawings or product shots deferred, how should later publication preserve the frozen revision? |
| Other generated deliverables | Which additional outputs should use the same freshness checks as renders? |
| Archive semantics | Does archiving mark a design in place or relocate it? How does that affect historical references to it? |
| Devbox compatibility | Which operating system, SolidCraft and Blender versions, and GPU are available for the first headless checks? |

## Proposed roadmap

1. Confirm the remaining architecture decisions. Use minimal files to check SolidCraft and KiCad path handling on the devbox, including opens and saves through `latest` and access to a frozen pinned component. Smoke-test SolidCraft preview and drawing export and one EEVEE render on the target setup.
2. Implement `hw-workspace` and the Python CLI against the agreed filesystem contract. Cover normal commands, safe render replacement and cleanup, validation, a ZIP export and restore round trip, failure recovery and preservation of historical data with automated tests.
3. Walk through a SolidCraft part iteration and assembly with a pinned external part, and a KiCad project with project-relative dependencies and manufacturing outputs. Verify a finished mechanical revision with a dimensioned drawing and EEVEE product shot before expanding the other skills.

## Proposed acceptance criteria

- A person can open any design's `latest` directory and immediately find the current engineering files and deliverables. Superseded outputs and agent working files stay out of that view.
- Initialization and design creation produce the agreed layout with no unused folders. A workspace can be moved to another parent directory and its `latest` links remain usable.
- Routine edits keep the version number. Freezing makes the revision read-only in place, with `latest` still pointing to it. An explicit new revision advances `latest` to a writable copy and preserves the outgoing revision. Failed operations preserve the previous active design and its contents.
- A variant advances its own `latest` and revision history independently. A frozen assembly's component references point to frozen revisions. It continues to open with those components when their designs advance.
- A workspace with no Git metadata can create, freeze, clone and validate a revision. Validation detects a frozen file that changes even if the filesystem permissions have been reset.
- Validation has deterministic diagnostics and exit codes. It detects invalid or broken `latest` links and missing or mutable dependencies within the agreed dependency model. Tests include paths that would escape the workspace and mutation attempts that would overwrite existing data.
- A native source edit, addition or deletion invalidates the previous dependency check until the references are checked again. A missing record and a checked empty list have distinct validation results.
- A board with a declared firmware dependency can freeze only with a valid local commit. Its firmware pin survives a branch change and validation reports a missing commit.
- A mechanical edit replaces registered previews at the same filenames. A failed render exposes a missing output and leaves no stale image presented as current. A completed iteration is reviewable through images on a laptop or phone.
- Finishing a mechanical design starts drawing and EEVEE product-shot preparation. A reviewer can request changes within the editable revision or defer a deliverable. Deferred work is visible in the continuation handoff. Editable Blender scenes and render inputs are kept under `agent/`.
- Export a project with an active revision, a frozen component, a variant, a firmware pin and deferred work. Restore it to a new location using the bundle guide. Verify links, frozen fingerprints, the firmware commit, toolchain requirements and the recorded next task. The source workspace and any existing restore destination are preserved.
- Cleanup previews the exact candidates without changing files. Cleanup and archiving obey the agreed policies and preserve active source files, historical revisions, and files referenced by them.
- The mechanical and KiCad examples can be opened in the selected native tools. Compatibility checks cover opening from both the symbolic and physical paths, relative references, and a native save round trip.
