---
name: hw-workspace
description: Initialize, edit, validate, freeze, export, or restore a filesystem-first hardware workspace with hw. Use for workspace structure, mechanical and electrical revisions, shared components, firmware pins, variants, and current design deliverables.
---

# Hardware workspace

Run `hw` inside the project. Read the project's `AGENTS.md` and `README.md` first. For an extracted continuation bundle, follow `RESTORE.md`. Run `hw status` and `hw validate` to see the active revisions and anything that needs attention.

Use `hw init <project>` to start a local Git workspace with standard ignore and attribute files. Use `--no-git` when the user requests a filesystem-only project. Track native engineering files, published deliverables, relative `latest` links and the records under `agent/hw/` together.

## Use the project toolchain

Use SolidCraft for mechanical authoring, assembly edits, review snapshots and dimensioned drawings. Use `solidcraft-cli` or the configured SolidCraft MCP. Save simple designs as native SolidCraft JSON when the project tracks them in Git. For import-heavy designs, keep the `.sc` container and use SolidCraft's Git text diff driver when useful. Preserve the format of existing designs.

Use PCBCraft for new electrical designs. Use the PCBCraft editor or its live MCP to save authored changes. Use `pcbcraft-cli mcp` for supported headless operations, and confirm the files were saved before treating a change as complete. Save a native project folder such as `latest/pcb/` with its `project.json`, sheets, boards, library and assets together. Use `.pc` for a packed project. Keep existing KiCad designs in KiCad unless the human asks to migrate them. After an approved import, review the import report and verify the schematic, layout and manufacturing outputs with the native tools.

Use FieldCraft for supported structural, thermal and fluid simulations, through `fieldcraft-cli run` with a JSON command script or the configured FieldCraft MCP. Keep replayable journals, case inputs, saved `.fieldcraft` models and raw results under `agent/`. Record the source design revision, assumptions, boundary conditions and validation checks. If FieldCraft cannot open the SolidCraft design format, use a STEP export of the same revision as the solver input and record the export settings. Publish readable simulation summaries and relevant images under the design's `simulations/`. Use the project-selected solver for other analyses, such as ngspice for SPICE. Use Blender EEVEE for finished product shots.

If a selected tool is missing or fails a required operation, run `hw prereq` and explain the blocker. Get the user's direction before switching authoring tools, migrating a native design, or changing the solver.

## Edit, verify, and preserve

1. Open the editable `latest` revision. Keep routine edits in this revision. A human must decide when to freeze or make another revision. Run `hw version freeze <design>` or `hw version new <design>` at their direction.
2. Inspect native references with the authoring tool after changes. Record the verified workspace-relative paths with `hw deps set <design> [exact-file-paths...]`, using an empty list for a design without shared components. Use `--input <revision-relative-file>` for relevant sources outside the recognized CAD formats. A frozen assembly must pin frozen component versions. If an application resolves dependencies differently through `latest`, use the physical revision path and verify the restored path before relying on it.
3. Use `hw firmware new <name>` to create a local firmware repository. When the user supplies a remote, use `hw firmware add <name> <url>` to link an existing repository as a submodule or to register the local checkout after its first commit is on the remote. Use `hw deps set <design> ... --firmware firmware/<repo>@<full-commit-id>` to pin the board's firmware. A repo path alone records a pending pin during iteration. Include all native dependency paths when updating the record.
4. Use `hw variant new <design> <name>` to start an independent variant. It starts with an empty `v001`. When reusing files, inspect and recheck the relative native references after moving them to the variant's deeper location. Archive in place with `hw archive <design>` when asked.

## Refresh review outputs

After a mechanical edit, remove stale managed renders in the editable revision and regenerate the affected views in the same task. Keep filenames and camera angles stable for comparison. For example:

```bash
hw clean mechanical/bracket --apply
mkdir -p agent/tmp
stage=$(mktemp -d agent/tmp/bracket.XXXXXX)
source_hash=$(hw output source mechanical/bracket)
solidcraft-cli snapshot mechanical/bracket/latest/bracket.sc --view iso --no-grid --no-axes --out "$stage/preview-iso.png" &&
  hw output publish mechanical/bracket preview-iso.png "$stage/preview-iso.png" --source "$source_hash"
hw validate
```

Publish generated drawings, manufacturing files and reports the same way using paths such as `drawings/bracket.pdf` or `manufacturing/board-F_Cu.gbr`. Stage work in `agent/`. Report renderer errors and missing output. Retire a managed output explicitly with `hw output retire <design> <filename>` when it is intentionally removed from the deliverables.

When a human asks to finish a design, prepare dimensioned drawings and Blender EEVEE product shots from the current geometry. Ask for review while the revision is editable. Put `.blend` scenes and reusable rendering assets under `agent/`, and publish finished images and drawings with the design. Record deferred items in `agent/handoff.md`. A human can freeze a checkpoint while those items are pending. To publish deferred work after that freeze, they can choose an explicit new revision.

## Continue elsewhere

Before `hw export`, record the next task and deferred work in `agent/handoff.md`, and project-specific tool versions, installation sources and prerequisites in `agent/toolchain.md`. Preserve raw data needed to reproduce results. Keep credentials outside the workspace or list sensitive files in `agent/export-ignore.txt` with one exact workspace-relative path per line. The ZIP is a local handoff for a person to copy where they need it.

To restore, follow the bundle guide, run `hw restore <bundle-or-zip> <new-directory>`, and resolve any workspace checks or missing tools affecting the next task before resuming.
