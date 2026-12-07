# Hardware Development Skill

A small CLI tool and skills for structuring directory and file based hardware design and development projects.

`hw` is a Rust CLI for personal engineering, DIY electronics, mechanical design and prototyping. Projects stay browsable with ordinary file tools and editable in their native engineering applications.

## Install on a Linux devbox

Download the v0.2.0 archive matching `uname -m` and `SHA256SUMS` from the release. The archives contain standalone Linux binaries for x86-64 and ARM64. [v0.2.0 release](https://github.com/addestromberg/hardware-development-skill/releases/tag/v0.2.0)

```bash
sha256sum --check --ignore-missing SHA256SUMS &&
  tar -xzf "hw-v0.2.0-linux-$(uname -m).tar.gz" hw &&
  install -D -m 755 hw ~/.local/bin/hw
```

With `~/.local/bin` on your `PATH`, run `hw --version` and `hw prereq`. Use the inventory to set up Codex and the native tools that the project needs. To build from source, run `cargo install --locked --path .` from a checkout with stable Rust.

After updating an existing installation, run `hw skills install` from each workspace where the skill is installed, then start a fresh Codex session.

The Git setup and firmware commands below are available on the `development` branch. Use the source install to try them with the current release still at v0.2.0.

## Start or restore a project

For a new project:

```bash
hw init my-project
cd my-project
hw skills install
hw design new mechanical mirror-assembly
hw status
```

Open the project in Codex and invoke the [`$hw-workspace` skill](skills/hw-workspace/SKILL.md). The generated `AGENTS.md` records the rules for checking references, replacing renders and making deliberate revisions.

`hw init` creates an empty local Git repository on `main` and writes `.gitignore` and `.gitattributes`. Make the first commit and add a remote with ordinary Git commands when you are ready. Use `hw init my-project --no-git` for a filesystem-only workspace.

To continue an existing project, extract its ZIP and ask Codex to restore the project using `RESTORE.md` and `toolchain.json`. You can also restore directly from the ZIP:

```bash
hw restore my-project.zip my-project
cd my-project
hw skills install
hw validate
```

`hw skills install` copies the bundled skill to the workspace's `.agents/skills/` directory. Use `hw skills install --user` to install it once for all your projects. An identical install is safe to repeat. The installer refreshes stock skill files. A workspace install also updates the stock project `AGENTS.md`. Locally edited instructions are preserved. [Codex skill install paths](https://developers.openai.com/api/reference/cli)

## Workspace specification

Projects have a root `README.md` and `AGENTS.md`. Create the other root directories as work calls for them. The workspace files and links are sufficient to create, preserve and validate revisions. `hw` works in ordinary directories without Git.

| Path | Contents |
| --- | --- |
| `mechanical/` | Native mechanical designs, assemblies and parts |
| `electrical/` | Native PCBCraft projects, plus existing KiCad designs and supporting files |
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
│       ├── assembly.sc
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

The core Rust CLI uses filesystem records, relative symbolic links and local commands. Git supports workspace history, separate firmware repositories and commit pins. Native engineering tools run on the devbox and generate files the CLI can track.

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
hw restore /path/to/extracted-bundle /path/to/restored-project
```

`hw-workspace` comes first. `hw-mechanical`, `hw-electrical`, `hw-validation` and `hw-documentation` follow once the workspace workflow has been tested with real designs. Each skill follows this specification and is independently usable. The project has no database, web application, required MCP service, or enterprise lifecycle system.

## Dependency verification

Keep a small record under `agent/` for each revision that uses shared components. Record the pinned, workspace-relative targets. The native design is the source for what it actually references. `hw-workspace` must instruct agents to inspect the native references, update the record in the same task as the design edit, and run `hw validate` before marking the task complete.

Validation must flag missing, stale, and broken dependency records. An edit that leaves the record out of sync must invalidate the previous check. When references need to be inspected in the native application, refresh the record only after that inspection.

Store a fingerprint of the native source files that were checked. If a checked file changes or the source file set changes, ask the agent to recheck the native references before refreshing the fingerprint. A design with dependency-bearing native files and no shared components can record an empty dependency list so validation can distinguish a checked design from one that still needs a check.

## Firmware

Firmware uses Git for its own development history. Mechanical and electrical designs use `hw` filesystem revisions. One firmware repository can serve several electrical designs or revisions.

Run `hw firmware new controller` to initialize a local Git repository in `firmware/controller`. Make its first commit and push it to a remote you choose. Then link it to the hardware project as a submodule.

```bash
hw firmware add controller https://github.com/your-account/controller-firmware.git
```

The same command clones an existing firmware repository if the folder is absent. It stages `.gitmodules` and the firmware commit reference for the next hardware project commit. Use `git clone --recurse-submodules` to check out the hardware project with its firmware, or `git submodule update --init --recursive` after cloning. After publishing new firmware commits, stage the firmware path in the hardware repo when you want to advance its submodule checkout.

A board revision that declares a firmware dependency can freeze once it has an explicit, locally verifiable firmware commit. Record the repository's workspace-relative path and the full Git commit ID in the board's frozen revision metadata under `agent/`. A board without a firmware dependency can freeze on its own. An editable board can declare a firmware dependency before its commit is chosen.

`hw status` shows the pinned commit, and `hw validate` checks that the commit exists in the named repository and that the pin agrees with the frozen revision record. Advancing a firmware branch leaves the pin intact. The CLI uses local Git queries for verification. The firmware repository keeps its own working tree and history.

## Renders and drawings

Renders are the primary review surface during mechanical iteration. After a successful part or assembly edit, the agent refreshes the affected preview views in the same task and makes the new images available for review. Use stable filenames such as `renders/preview-iso.png` and `renders/preview-front.png` so successive iterations can be compared from the same camera angles.

- Track generated outputs and their input fingerprints under `agent/`. When inputs change, remove the stale managed render from the editable revision and generate its replacement in a staging directory under `agent/`. Publish the completed image at the same filename after verifying that its inputs are still current.
- A render failure leaves the image missing and the failure visible in validation. Use `hw clean --dry-run` to list stale managed deliverables, and `hw clean --apply` to remove them from editable revisions. `hw output publish` can also track drawings, manufacturing outputs and reports when produced. Frozen revisions and human-authored files are preserved.
- When a human asks to finish a mechanical design, the agent prepares dimensioned drawings in `drawings/` and Blender EEVEE product shots in `renders/`. Keep the revision editable during review so the human can iterate on dimensions, camera angles, materials and lighting. The human can defer either deliverable. Record the pending work under `agent/` and carry it into the continuation handoff. A human can choose to freeze with work pending. Publishing deferred files after that point requires an explicit new revision.
- Use the finished geometry, materials that represent the intended part, and lighting and camera angles that show its form and details. Put Blender scenes, lighting setups, source assets used for rendering and intermediate geometry exports under `agent/`. The rendered images are the deliverables. Freezing remains a separate, explicit decision.
- SolidCraft documents drawing-sheet exports through `drawing.export`, including vector PDF. Verify drawing automation in the installed build and inspect the resulting dimensions and sheet before publishing it. [SolidCraft command reference](https://docs.solidcraft.io/reference/commands.html)

## Target development environment

Run `hw prereq` on a new devbox, including before creating or restoring a project. Use `hw prereq --json` when you want Codex or a script to read the inventory. It reports installed versions, missing tools, tested baselines, and upstream install sources. For example, an older Blender version is flagged for review against the version used in the headless smoke test. Use the versions your project needs and run a representative smoke test after setup.

The inventory includes SolidCraft, PCBCraft, FieldCraft, Blender, Codex and Git. It also checks KiCad for existing projects and ngspice, OpenFOAM and CalculiX for cases that use those tools. MCP status reflects Codex configuration. Verify connectivity and native tool behavior on the devbox.

Use SolidCraft for mechanical CAD, PCBCraft for new electrical designs, FieldCraft for supported structural, thermal and fluid simulations, and Blender EEVEE for finished product shots. Keep existing KiCad projects in their native workflow. Use ngspice for SPICE and the project-selected solver for cases outside FieldCraft's capabilities. Record project-specific versions and solver choices in `agent/toolchain.md`; exports carry it alongside the detected `toolchain.json`.

For vendor-backed agent authoring, you can register the headless MCP tools with Codex. [PCBCraft MCP](https://github.com/tangency-labs/pcbcraft/blob/v0.2.0/docs/mcp.md) · [FieldCraft MCP](https://github.com/tangency-labs/fieldcraft/blob/v0.9.1/docs/mcp.md)

```bash
codex mcp add pcbcraft -- pcbcraft-cli mcp
codex mcp add fieldcraft -- fieldcraft-cli mcp --headless
```

Check headless snapshots, board exports and simulation runs on the target devbox. For SolidCraft-to-FieldCraft exchange, use a STEP export of the pinned design when the installed FieldCraft cannot read the SolidCraft format. Verify Blender EEVEE with the installed build and graphics driver. Publish readable simulation summaries and charts with the design. Keep native solver cases, retained raw output and reproducibility inputs under `agent/`. [Blender EEVEE limitations](https://docs.blender.org/manual/en/latest/render/eevee/limitations/limitations.html)

## Native files and Git

Use Git for source history and review, and keep `hw` revisions and pinned component paths for design milestones. The generated `.gitignore` covers common credentials, scratch files and standalone firmware repos. Add project-specific ignore rules for disposable tool output. Design files and deliverables, including binary manufacturing files and ZIPs, can be tracked. The generated `.gitattributes` preserves line endings for revision fingerprints, enables JSON diffs and assigns the SolidCraft diff driver. To enable the driver locally, run `git config --local diff.solidcraft.textconv 'solidcraft-cli textconv'` with SolidCraft installed.

| Tool | What to track for readable changes |
| --- | --- |
| SolidCraft | Save simple models as native `.json`. Keep `.sc` containers for designs with large embedded imports and use SolidCraft's `textconv` driver for local Git diffs. [SolidCraft file formats](https://github.com/tangency-labs/solidcraft/blob/v0.57.0/docs/book/src/guide/files.md#designs-in-git) |
| PCBCraft | Commit the complete native project folder, including `project.json`, sheets, boards, pinned libraries and assets. Use `.pc` as a packed project. [PCBCraft project storage](https://github.com/tangency-labs/pcbcraft/blob/v0.2.0/docs/formats/native-project-storage.md#file-encodings-and-save-behavior) |
| FieldCraft | Track the replayable JSON journal and its geometry inputs. A native `.fieldcraft` file is a ZIP containing model and journal JSON and additional data such as meshes and results. [FieldCraft file format](https://github.com/tangency-labs/fieldcraft/blob/v0.9.1/docs/formats/fieldcraft.md) |

Keep the relative `latest` links and the dependency and integrity records under `agent/hw/` with the workspace. Git checkouts preserve symlinks on the supported Linux devbox. Use continuation ZIPs to preserve empty directories and restore read-only permissions. Transfer the design repository separately if you want to keep its Git history. Open and validate native designs after merging edits.

## Portable project export and restore

Run `hw export` from the workspace to write a continuation ZIP to a chosen local path. Copy the completed file to Proton Drive, an external disk or another storage location. Export is separate from changing a design's lifecycle with `hw archive`.

- Package the engineering workspace, current and frozen revisions, variants, documentation, dependency and integrity records, and agent files needed to continue or reproduce work. Include project-owned render inputs, retained solver data and firmware history, including pinned commits and in-progress working files. Leave out disposable logs and caches, host credentials and secret values. Report missing data needed for continuation.
- Put a `RESTORE.md` at the bundle root. It tells a human or Codex how to get a compatible `hw` version, restore the project, check and install missing tools, and find the current task and deferred work. Record the project toolchain with tool versions, installation sources, project-owned configuration, and relevant host requirements such as the graphics stack for EEVEE. Record project-specific tools in `agent/toolchain.md`, and the active task and pending work in `agent/handoff.md`. Put any additional sensitive files to omit in `agent/export-ignore.txt`, one exact workspace-relative file or directory per line. Complete local SHA-1 firmware repositories, including initialized submodules, restore as standalone checkouts with their history and working changes. Reconnect remotes when needed on the restored machine.
- Restore verifies file checksums from the export manifest, recreates relative symbolic links and read-only state for frozen revisions, and runs workspace validation. Record link targets in the manifest so restore can rebuild them when a ZIP extractor does not preserve links. Restore into a new workspace. Codex follows the guide to install tools where needed, resolve checks relevant to the task, and resume the recorded work.
- A continuation request can start with, “Restore this project for continuation,” from the extracted bundle. The restore guide should work on a fresh machine where the project tools have yet to be installed.

## Design decisions

- Shared components are ordinary versioned mechanical or electrical designs. Variants start with an empty editable `v001`, so an agent can intentionally reuse geometry and verify any references affected by the new location.
- Archiving freezes the active revision and marks the design in place. Its path, historical versions and existing pins remain usable.
- The CLI checks declared dependencies and registered generated outputs. CAD authoring, review of native references, finished drawings and product-shot composition remain tasks for the workspace skill and native tools.
- Follow-up work uses representative projects on the target devbox to qualify application versions and project-relative dependencies before expanding the mechanical, electrical, validation and documentation skills.

## Acceptance criteria

- A person can open any design's `latest` directory and immediately find the current engineering files and deliverables. Superseded outputs and agent working files stay out of that view.
- Initialization and design creation produce the agreed layout with no unused folders. A workspace can be moved to another parent directory and its `latest` links remain usable.
- Routine edits keep the version number. Freezing makes the revision read-only in place, with `latest` still pointing to it. An explicit new revision advances `latest` to a writable copy and preserves the outgoing revision. Failed operations preserve the previous active design and its contents.
- A variant advances its own `latest` and revision history independently. A frozen assembly's component references point to frozen revisions. It continues to open with those components when their designs advance.
- A workspace with no Git metadata can create, freeze, clone and validate a revision. Validation detects a frozen file that changes even if the filesystem permissions have been reset.
- A new Git workspace can be committed and cloned with its relative links, frozen revision records and managed deliverables intact. Firmware submodules can be checked out with the hardware project and restored independently from a continuation ZIP.
- Validation has deterministic diagnostics and exit codes. It detects invalid or broken `latest` links and missing or mutable dependencies within the agreed dependency model. Tests include paths that would escape the workspace and mutation attempts that would overwrite existing data.
- A native source edit, addition or deletion invalidates the previous dependency check until the references are checked again. A missing record and a checked empty list have distinct validation results.
- A board with a declared firmware dependency can freeze only with a valid local commit. Its firmware pin survives a branch change and validation reports a missing commit.
- A mechanical edit replaces registered previews at the same filenames. A failed render exposes a missing output and leaves no stale image presented as current. A completed iteration is reviewable through images on a laptop or phone.
- Finishing a mechanical design starts drawing and EEVEE product-shot preparation. A reviewer can request changes within the editable revision or defer a deliverable. Deferred work is visible in the continuation handoff. Editable Blender scenes and render inputs are kept under `agent/`.
- Export a project with an active revision, a frozen component, a variant, a firmware pin and deferred work. Restore it to a new location using the bundle guide. Verify links, frozen fingerprints, the firmware commit, toolchain requirements and the recorded next task. The source workspace and any existing restore destination are preserved.
- Cleanup previews the exact candidates without changing files. Cleanup and archiving obey the agreed policies and preserve active source files, historical revisions, and files referenced by them.
- Mechanical, electrical and simulation examples can be opened in the selected native tools. Compatibility checks cover opening from both the symbolic and physical paths, relative references, and a native save round trip.

## Testing

Run `cargo test --locked` for CLI integration tests. They exercise explicit freezes, independent variants, pinned components, stale renders and export/restore with a firmware repository. Run `cargo clippy --all-targets -- -D warnings` with Clippy installed.

The headless Linux smoke run used SolidCraft 0.55.0, KiCad 9.0.2 and Blender 4.3.2. It checked a SolidCraft assembly with a relative pin after moving the source workspace aside, a dimensioned PDF, an EEVEE product shot, KiCad Gerber and drill output, and a KiCad project-relative STEP model before and after restoring the workspace. A later smoke run verified a PCBCraft 0.2.0 project folder and netlist inspection after Git checkout, replayed a FieldCraft 0.9.1 cantilever journal, and checked STEP exchange for a SolidCraft model newer than FieldCraft’s native reader. Repeat the checks relevant to your project on the target devbox and graphics stack.

## Releases

Set the version in `Cargo.toml` and update `Cargo.lock`, then push a matching tag such as `v0.1.0` from the release commit. The release workflow tests the CLI and builds static Linux binaries for x86_64 and aarch64. GitHub publishes the archives and `SHA256SUMS` after both builds pass.
