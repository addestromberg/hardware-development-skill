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
```

`hw-workspace` comes first. `hw-mechanical`, `hw-electrical`, `hw-validation` and `hw-documentation` follow once the workspace workflow has been tested with real designs. Each skill follows this specification and is independently usable. The project has no database, web application, required MCP service, or enterprise lifecycle system.

## Dependency verification

Keep a small record under `agent/` for each revision that uses shared components. Record the pinned, workspace-relative targets. The native design is the source for what it actually references. `hw-workspace` must instruct agents to inspect the native references, update the record in the same task as the design edit, and run `hw validate` before marking the task complete.

Validation must flag missing, stale, and broken dependency records. An edit that leaves the record out of sync must invalidate the previous check. When references need to be inspected in the native application, refresh the record only after that inspection.

**Proposed freshness check.** Store a fingerprint of the native source files that were checked. If a checked file changes or the source file set changes, ask the agent to recheck the native references before refreshing the fingerprint. A design with dependency-bearing native files and no shared components can record an empty dependency list so validation can distinguish a checked design from one that still needs a check.

## Firmware

Firmware uses Git for its own development history. Mechanical and electrical designs use `hw` filesystem revisions. One firmware repository can serve several electrical designs or revisions.

**Proposed freeze rule.** A board revision that declares a firmware dependency can freeze once it has an explicit, locally verifiable firmware commit. Record the repository's workspace-relative path and the full Git commit ID in the board's frozen revision metadata under `agent/`. A board without a firmware dependency can freeze on its own. An editable board can declare a firmware dependency before its commit is chosen.

`hw status` shows the pinned commit, and `hw validate` checks that the commit exists in the named repository and that the pin agrees with the frozen revision record. Advancing a firmware branch leaves the pin intact. The CLI uses local Git queries for verification. The firmware repository keeps its own working tree and history.

## Architecture interview

| Decision | Question to resolve |
| --- | --- |
| Variants and shared components | Where do shared components live, do variants start as copies, and how should a variant preserve relative native references after moving to a deeper path? |
| Firmware association | Confirm the proposed rule that a board declaring a firmware dependency must pin a commit before freezing. |
| Generated output freshness | Which outputs should the CLI track, and should it report, quarantine, or remove stale deliverables when sources change? |
| Archive semantics | Does archiving mark a design in place or relocate it? How does that affect historical references to it? |
| Application and platform support | Which operating systems and mechanical authoring applications must work for the first release? Which sample design should exercise external parts and symbolic links? |

## Proposed roadmap

1. Agree on the architecture and choose a mechanical application and operating system for the first compatibility check. Use minimal projects to test opening and saving through `latest`, relative dependency resolution, and opening an older pinned revision.
2. Implement `hw-workspace` and the Python CLI against the agreed filesystem contract. Cover normal commands, validation, failure recovery and preservation of historical data with automated tests.
3. Walk through one representative mechanical project with an external part and one KiCad project with project-relative dependencies and manufacturing outputs. Record observed compatibility and resolve workflow blockers before expanding the other skills.

## Proposed acceptance criteria

- A person can open any design's `latest` directory and immediately find the current engineering files and deliverables. Superseded outputs and agent working files stay out of that view.
- Initialization and design creation produce the agreed layout with no unused folders. A workspace can be moved to another parent directory and its `latest` links remain usable.
- Routine edits keep the version number. Freezing makes the revision read-only in place, with `latest` still pointing to it. An explicit new revision advances `latest` to a writable copy and preserves the outgoing revision. Failed operations preserve the previous active design and its contents.
- A variant advances its own `latest` and revision history independently. A frozen assembly's component references point to frozen revisions. It continues to open with those components when their designs advance.
- A workspace with no Git metadata can create, freeze, clone and validate a revision. Validation detects a frozen file that changes even if the filesystem permissions have been reset.
- Validation has deterministic diagnostics and exit codes. It detects invalid or broken `latest` links and missing or mutable dependencies within the agreed dependency model. Tests include paths that would escape the workspace and mutation attempts that would overwrite existing data.
- A native source edit, addition or deletion invalidates the previous dependency check until the references are checked again. A missing record and a checked empty list have distinct validation results.
- Under the proposed firmware rule, a board with a declared firmware dependency can freeze only with a valid local commit. Its firmware pin survives a branch change and validation reports a missing commit.
- Cleanup previews the exact candidates without changing files. Cleanup and archiving obey the agreed policies and preserve active source files, historical revisions, and files referenced by them.
- The mechanical and KiCad examples can be opened in the selected native tools. Compatibility checks cover opening from both the symbolic and physical paths, relative references, and a native save round trip.
