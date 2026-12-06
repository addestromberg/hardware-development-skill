# Hardware workspace

Use `hw-workspace` and `hw` from this project. For a continuation bundle, begin with its `RESTORE.md`.

- Use SolidCraft for mechanical CAD, PCBCraft for new boards, FieldCraft for supported structural, thermal and fluid simulations, and Blender EEVEE for product shots. Keep existing KiCad designs in KiCad. Run `hw prereq` if a tool is missing, and get the human's direction before changing tools or native formats.
- Work in the editable revision that `latest` points to. Freeze or create a revision only when the human requests it. Preserve frozen revisions and pin shared components to exact frozen revision paths for a freeze.
- Inspect native references as part of each design edit. Run `hw deps set` for the revision with the checked workspace-relative dependencies, including an empty list when there are none. Run `hw validate` before marking the task complete.
- Refresh affected previews after each mechanical edit. Remove stale managed renders with scoped `hw clean --apply`, capture `hw render source` before rendering, stage images under `agent/`, then publish at stable filenames with `hw render publish`. Report failed renders.
- On a request to finish, prepare dimensioned drawings and Blender EEVEE product shots for review. Keep Blender scenes and staging files under `agent/`. Record deferred outputs, tool versions and the next task under `agent/` when they matter to continuation.
- Put project plans, requirements and test reports in `documentation/`. Keep caches, logs, raw simulation data and working state under `agent/`. Publish readable simulation summaries and relevant charts with the design.
