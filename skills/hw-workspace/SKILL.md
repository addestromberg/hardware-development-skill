---
name: hw-workspace
description: Initialize, edit, validate, freeze, export, or restore a filesystem-first hardware workspace with hw. Use for workspace structure, mechanical and electrical revisions, shared components, firmware pins, variants, and current design deliverables.
---

# Hardware workspace

Run `hw` inside the project. Read the project's `AGENTS.md` and `README.md` first. For an extracted continuation bundle, follow `RESTORE.md`. Run `hw status` and `hw validate` to see the active revisions and anything that needs attention.

## Use the project toolchain

Use SolidCraft for mechanical authoring, assembly edits, review snapshots and dimensioned drawings. The default headless tool is `solidcraft-cli` and the native format is `.sc`. Use the configured SolidCraft MCP for these tasks when the project chooses it. Use KiCad for electrical designs and Blender EEVEE for finished product shots.

If SolidCraft is missing or fails a required operation, run `hw prereq` and explain the blocker. Get the user's direction before switching CAD applications or converting a native design to a different authoring format. Follow an explicit project toolchain choice for existing designs.

## Edit, verify, and preserve

1. Open the editable `latest` revision. Keep routine edits in this revision. A human must decide when to freeze or make another revision. Run `hw version freeze <design>` or `hw version new <design>` at their direction.
2. Inspect native references with the authoring tool after changes. Record the verified workspace-relative paths with `hw deps set <design> [exact-file-paths...]`, using an empty list for a design without shared components. Use `--input <revision-relative-file>` for relevant sources outside the recognized CAD formats. A frozen assembly must pin frozen component versions. If an application resolves dependencies differently through `latest`, use the physical revision path and verify the restored path before relying on it.
3. Link a firmware checkout with `hw deps set <design> ... --firmware firmware/<repo>@<full-commit-id>`. A repo path alone records a pending pin during iteration. Include all native dependency paths when updating the record. Use ordinary Git commands for firmware work.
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
