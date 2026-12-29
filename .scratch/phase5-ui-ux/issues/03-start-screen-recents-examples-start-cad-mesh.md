# 5-03: Start Screen, Recent Cases, Bundled Examples and Start from CAD/Mesh

**Status:** ready-for-agent

**Blocked by:** 5-01, 5-02

**What to build:**
Add the no-project Start Screen and its entry flows: New/Open, bundled examples copied to a user-writable directory, persisted recent cases, and the unified `Start from CAD / Mesh…` workflow for `.stp/.step/.brep/.geo/.msh` inputs.

**Acceptance criteria:**
- [ ] When no project is open, Start Screen shows New Analysis Case, Open Analysis Case, Open Example, Start from CAD/Mesh, recent cases (max 8, missing paths pruned, Clear Recent) and Gmsh prerequisite status.
- [ ] `.app/Contents/Resources/examples/` packages `cantilever_q4`, `stp_plate_2d`, `stp_box_3d`; Open Example copies to `~/Documents/rust-fem/examples/<name>` and handles existing target via Open existing / Copy fresh / Cancel without modifying app resources.
- [ ] Recent cases persist in `~/Library/Application Support/rust-fem Pre-Post/recent.json` with dedupe/prune/clear behavior.
- [ ] Start from CAD/Mesh guides case path -> input file -> optional MeshSizeMax -> existing background job; success opens the new project in Setup (CAD) or Mesh (`.msh`); failure leaves a clean empty project with structured diagnostics.
- [ ] Default tests use fake Gmsh/InlineJobRunner or temp paths; tests cover Start Screen actions, example copy/conflict, recent store and both start flows.
