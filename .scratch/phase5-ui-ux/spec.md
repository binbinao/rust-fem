# rust-fem Phase 5 — GUI Usability & Interface Redesign Spec

**Status:** ready-for-agent

## Problem Statement

The desktop **Pre/Post Processor** now covers a complete linear-analysis workflow (Open/Create **Analysis Case**, STP/BREP/`.geo` mesh generation, material/BC/load editing, Check Model/Solve, Results, node probe, save). The current UI is functional but hard to use:

- There is no visible **Primary Workflow** or next action: eight equal-weight toolbar buttons, hover-only disabled reasons, and no progress/status model.
- The left tree mixes Mesh, Physical Group, Material, Boundary Conditions, Loads, Body Force, Analysis and Results into one flat column.
- STP-generated Physical Groups such as `curve_4` / `surface_5` are opaque; BC/load binding is only a combo box and the viewport does not support assigning a target group.
- The viewport is squeezed by fixed-width side panels and a default-expanded 130 px diagnostics log; there is no orientation reference or view preset control.
- The Inspector is a dense series of raw labels and controls; Results mixes display controls, node probe and the long Analysis Report in one scroll.
- The UI is English-only while the product documentation and primary users are Chinese; `egui` currently has no CJK font configured.
- There is no Start Screen, recent-case list or bundled example entry for the packaged application.

Phase 5 is a **UX/UI redesign of the existing linear GUI workflow**, not a solver feature expansion.

## Solution

Deliver a Chinese-first, workflow-guided, themeable desktop **Pre/Post Workbench** that preserves all existing core/CLI/`case.json`/result contracts:

- A **Start Screen** with New, Open, bundled Examples, unified **Start from CAD/Mesh** and persisted recent cases.
- A compact top app bar with project identity/state, a non-blocking four-step **Workflow Stepper** (`Mesh → Setup → Solve → Results`), **Primary Action** buttons per step, Save and theme toggle.
- A stage-grouped collapsible **Model Outline** (Mesh + Physical Groups, Setup, Solve, Results), a structured right **Inspector**, and a viewport-first center workspace.
- **Geometry Descriptor** labels, filterable Physical Group lists and **Viewport Target Pick** for BC/load binding.
- Collapsible **Diagnostics Drawer**, actionable **Step Blocker** banner and contextual background-task status.
- Reorganized Results sections (`Display`, `Probe`, `Analysis Report`), compact result legend and viewport navigation baseline (`Fit`, `Front/Top/Right/Iso`, XYZ Orientation Gizmo).
- A Chinese UI with canonical English domain terms retained, bundled Noto Sans SC CJK font fallback, and Dark/Light/System **Design Tokens**.
- Opt-in real-Gmsh tests remain real-Gmsh; default tests remain GPU- and Gmsh-free.

## User Stories

1. As a first-time user, I can start from a Start Screen with clear New/Open/Example/CAD-Mesh actions and recent cases instead of an empty viewport and grey disabled buttons.
2. As a user without a project, I can choose `Start from CAD/Mesh…`, select a new `case.json` path and a `.stp`/`.step`/`.brep`/`.geo`/`.msh` input, and land in the right workflow step after success.
3. As a user, I can open a bundled example from the Start Screen; the example is copied to my working directory first and never edits the `.app` bundle.
4. As a user, I always see which Workflow Step I am in and what the next primary action is.
5. As a user, I can click any Workflow Step at any time; steps inform/guide me but never lock me out of free navigation.
6. As a user, when Solve or Check Model is blocked I see a plain Chinese reason with a clickable route to the exact field/outline item, not only a hover tooltip.
7. As a user, I can navigate the Model Outline grouped by workflow stage and collapse sections so the workspace stays scannable.
8. As a user, I can filter Physical Groups by name, dimension or Geometry Descriptor, and see raw names alongside useful geometry labels such as left edge / bottom face.
9. As a user, while editing a Dirichlet BC or Surface Traction, I can click `从视口拾取` and select the compatible boundary directly in the viewport instead of guessing `curve_*`/`surface_*` names.
10. As a user, I can use a compact top app bar with only the current step's main actions, global Save and theme toggle; secondary file actions live in File and Start Screen.
11. As a user, I can expand a Diagnostics Drawer only when needed; it filters Errors/Warnings/Info, jumps to targets and can be cleared, while the context banner shows the current blocking reason.
12. As a user, I can see background mesh generation/import/solve progress near the relevant step or action instead of in a crowded toolbar.
13. As a user, Results are organized into collapsible Display, Probe and Analysis Report sections, with compact legend and Min/Max node navigation.
14. As a user, I have an Orientation Gizmo with Fit and Front/Top/Right/Iso presets, plus XY axes/scale reference in 2D, without losing existing mouse orbit/pan/zoom/F controls.
15. As a Chinese user, the UI uses Chinese labels while preserving canonical terms such as `Mesh`, `Material`, `Boundary Conditions`, `Loads`, `Dirichlet`, `Surface Traction`, `Check Model`, `Solve`, `Results`, `Analysis Report` and `Node Probe`.
16. As a user, I can switch between Dark, Light and System themes; my choice, panel collapse state and recent cases persist across launches.
17. As a keyboard user, I can use standard file shortcuts, switch Workflow Steps, fit the view, cancel modal/pick mode, and see clear focus rings and accessible names for all controls.
18. As a maintainer, I can verify the redesign through `egui_kittest` behavior tests while core, CLI, `case.json`, VTU/JSON and Python oracle results remain unchanged.
19. As a maintenance/release owner, I can package the three bundled examples and the CJK font into the macOS `.app`, and I retain the existing manual screenshot/packaging smoke gate.
20. As a user who opens nonlinear/phase-field/shell/contact cases, I still get an explicit CLI-only rejection and guidance; Phase 5 does not add GUI support for those analysis types.

## Implementation Decisions

### 1. Scope and invariants

- Phase 5 changes only the `rust-fem-gui` presentation/interaction layer and GUI-local state/persistence.
- Core `rust-fem` solver/validation APIs, CLI behavior, `case.json` schema and VTU/JSON result contracts remain unchanged.
- GUI keeps the existing linear-elastic functional surface: STP/STP/BREP/`.geo` mesh generation via Gmsh, `.msh` import/conversion, Material, Dirichlet/BC/Loads, Check Model, Solve, Results and Save.
- GUI continues to safely reject nonlinear/phase-field/shell/contact configurations with localized guidance; no new solver support is added.
- Existing `AppState` workflow commands remain the integration seam; new UI-only state/commands may be added. Existing GUI behavior tests are updated for new labels/structure, not deleted.

### 2. UI shell and layout

- Default window `1280×800`; minimum window `1024×700`.
- Top chrome consists of:
  1. `MenuBar` (File/Analysis/Help);
  2. **App Bar**: project name + `Saved/Unsaved` status on the left, `Mesh → Setup → Solve → Results` Workflow Stepper in the center, `Save` + theme toggle on the right;
  3. **Step Action Bar**: only the current step's primary and secondary action(s), plus background job progress near the action.
- Left **Model Outline**: default `264 px`, resizable and collapsible; stage groups:
  - `Mesh`: Mesh summary, then Physical Groups grouped by dimension (`Curves`/`Surfaces`/`Points`), with filter and collapse;
  - `Setup`: Material, Boundary Conditions (`+ Dirichlet`), Loads (`+ Surface Traction`, `+ Nodal Force`), Body Force;
  - `Solve`: Validation summary item, Check Model status and issue count;
  - `Results`: Results summary/status (ready, stale, none).
- Right **Inspector**: default `340 px`, resizable and collapsible; context-sensitive for the selected outline item; form sections use section headers, help text, inline errors, unit labels and a consistent component style.
- Center viewport remains the primary canvas; diagnostics never permanently consumes its height.
- `Diagnostics Drawer`: collapsed default height `32 px`; expanded contents are a filterable list (Errors / Warnings / Info / All), Clear action, severity badges and target jumps. It remembers collapsed state in UI preferences.
- `Context Banner`: above the viewport/step content, shows the highest-priority Step Blocker (if any) and a direct action/link to resolve it.
- Side panel widths/collapse state are session-remembered and persisted in `~/Library/Application Support/rust-fem Pre-Post/preferences.json` along with the theme.

### 3. Workflow steps, state and primary actions

- `Workflow Step` order is fixed: `Mesh`, `Setup`, `Solve`, `Results`.
- Step status is derived from existing `AppState`/`ProjectState` values (mesh loaded, material defined/valid, BC/load parse errors, validation report, solve job, result presence/staleness); no parallel duplicated model state.
- Steps are non-blocking navigation/status controls:
  - clicking a step changes the Model Outline focus/Inspector context and preserves user freedom;
  - a blocked step shows its Blocking Reason in the step/banner, with a link to the target item;
  - steps have pending/active/ready/running/complete/blocked/stale states where applicable.
- Auto-advance:
  - successful mesh generation/import → select `Setup` (CAD) or `Mesh` then `Setup` (imported mesh);
  - successful Solve → select `Results`;
  - user manual navigation always overrides auto-advance.
- Primary actions per step:
  - `Mesh`: `Generate Mesh…` primary, `Import Mesh…` secondary;
  - `Setup`: `Check Model` primary;
  - `Solve`: `Solve` primary, `Check Model` secondary;
  - `Results`: no relocated primary button; global `Save` remains in the App Bar.
- File menu retains `New Analysis Case`, `Open Analysis Case`, `Save`, `Save As`, `Import Mesh…`, `Generate Mesh…`, `Quit`; Start Screen handles no-case entry points.

### 4. Start Screen, bundled examples and recent cases

- When no project is open, show a **Start Screen** with:
  - primary action cards/buttons: `新建 Analysis Case` (`New Analysis Case`), `打开 Analysis Case`, `打开示例` (`Open Example`), `从 CAD / Mesh 开始…`;
  - recent cases (max 8) with missing paths filtered at startup and `Clear Recent`;
  - Gmsh availability status/install guidance (read-only, does not block Start Screen);
  - application version/help hint.
- **Bundled Example**: package the three lightweight examples in `.app/Contents/Resources/examples/`:
  - `cantilever_q4` (GUI linear Quad4);
  - `stp_plate_2d` (STP import 2D Tri3);
  - `stp_box_3d` (STP import 3D Tet4).
- `Open Example` copies the selected example directory to `~/Documents/rust-fem/examples/<name>` and opens the copied `case.json`.
  - If destination exists, modal offers `Open existing` / `Copy fresh` / `Cancel`.
  - The `.app` resource directory is never modified.
- Recent cases persist to `~/Library/Application Support/rust-fem Pre-Post/recent.json` (max 8, newest first); paths are deduplicated and pruned if missing. Use JSON via existing serde dependencies; no new persistence crate required.
- **Start from CAD/Mesh** is a guided modal flow:
  1. choose new `case.json` path;
  2. choose input `.stp`/`.step`/`.brep`/`.geo`/`.msh`;
  3. for CAD input optionally enter `MeshSizeMax` (blank = auto); for `.msh` input skip mesh-size UI;
  4. start the existing background mesh generation/import job;
  5. success opens the new project in `Setup` (CAD) or `Mesh` (`.msh`) with Material selected for CAD; failure retains a clean empty project and structured diagnostic.
- Start Screen and File paths share the same `AppState` commands; no duplicate file-dialog behavior.

### 5. Physical Group UX

- **Geometry Descriptor** is derived at runtime from boundary cell geometry and the mesh bounding box:
  - compute group boundary cells/unique node bounds and mesh bbox;
  - if the group lies on one bbox boundary face/edge within `max(1e-9, 0.01 * bbox_diagonal)` tolerance (all group coordinates along that axis are near the bbox min/max), describe it as:
    - 2D: `左侧边 (x≈0)`, `右侧边 (x≈2)`, `底边 (y≈0)`, `顶边 (y≈1)`;
    - 3D: `左侧面 (x≈0)`, `右侧面`, `底面 (z≈0)`, `顶面 (z≈3)`, `前侧面` / `后侧面`;
  - otherwise fall back to a neutral descriptor with centroid, e.g. `边界曲线 (centroid x≈…, y≈…)` or `边界曲面 (centroid …)`;
  - never guess, never hide the raw Physical Group name, never modify `.msh` or `case.json`; display e.g. `curve_4 · 左侧边 (x≈0) (dim 1, tag 4)`.
- Model Outline Physical Groups support filtering by raw name, descriptor, dimension and tag; groups are grouped by dimension and collapsible.
- **Viewport Target Pick**:
  - in Dirichlet and Surface Traction inspector, the Group selector has a `从视口拾取` button;
  - entering pick mode selects only boundary groups with compatible dimension (`mesh.dim - 1`); incompatible groups are dimmed/shown as unavailable;
  - clicking a compatible boundary in the viewport highlights it and fills the current target group, then exits pick mode; `Esc` cancels;
  - a banner/status hint explains active pick mode; existing node picking for nodal BC/force remains supported.
- BC/load create buttons remain in their outline section; physical group edits remain read-only (no rename/create/delete in GUI).

### 6. Inspector, forms and diagnostics

- Inspector fields use a shared component vocabulary: section header, labeled control, unit suffix, help/error line, primary/secondary/danger button, collapsible group.
- Editing remains immediate-sync to `CaseConfig`; no `Apply`/`Cancel` buttons.
- Delete Boundary Condition/Surface Traction/Nodal Force requires a confirmation step (modal or inline confirm) because Phase 5 has no general undo/redo.
- All validation errors appear below the field and in the relevant outline item; no error is represented only by color.
- `Diagnostics Drawer`:
  - default collapsed (`32 px`), expands on demand; remembers collapsed state;
  - entries grouped/filterable by severity Errors/Warnings/Info; shows target link/button for validation diagnostics;
  - Clear removes user-visible diagnostics (does not hide active Step Blockers / validation state);
  - raw Gmsh log details remain available in an expandable detail view, not as the default main surface.
- Background job progress:
  - mesh generation/import stage appears near `Mesh` primary action and in the App Bar;
  - solving stage appears near `Solve` action and in the App Bar;
  - cancellation buttons stay attached to the running job.

### 7. Results workspace

- Results Inspector always shows status (solving / no result / stale / ready) in a banner; controls disabled when no valid result.
- Results sections are collapsible:
  - `Display`: Result Field, Deformed/Undeformed, Scale Mode, Custom scale, Effective scale, Color Range, Manual min/max, Reset Auto;
  - `Probe`: selected Node Probe with coordinates, displacement components/magnitude, Nodal von Mises, reaction components and current field value; when no node selected show a hint to click a node or Min/Max;
  - `Analysis Report`: aligned key-value rows for Nodes, Domain elements, Total DOFs, Free DOFs, Relative residual, Equilibrium relative error, Max displacement norm, Reaction sum;
- Legend overlay remains at bottom-left of the viewport as a compact card with field/unit, color bar, min/max, deformation scale, Min/Max node controls; no duplicate full Analysis Report in the legend.
- Results field/scale/range semantics, result integrity guard and stale-result behavior are unchanged from Phase 1–4 GUI.

### 8. Viewport navigation and orientation

- Viewport top-right compact controls:
  - `Fit` (existing `F` shortcut);
  - `Front`, `Top`, `Right`, `Iso` presets for 3D; 2D exposes `XY` / reset view;
  - XYZ **Orientation Gizmo** with readable axis colors/labels and clickable axis/view hints.
- 2D view displays XY coordinate axes and a scale reference derived from the camera/model bbox; 3D view uses XYZ orientation gizmo.
- Phase 5 does not add a default ground grid in 3D; the viewport background stays clean and model-focused.
- Existing orbit/pan/zoom, fit, deformed mesh, result legend and node probe screen-space picking remain functional.
- Result colorbar remains the existing blue→cyan→yellow→red mapping; do not change field data.

### 9. Language, typography, themes and Design Tokens

- UI copy is **Chinese-first**, preserving canonical domain terms in English where defined by GLOSSARY (`Mesh`, `Material`, `Boundary Conditions`, `Loads`, `Dirichlet`, `Surface Traction`, `Nodal Force`, `Body Force`, `Check Model`, `Solve`, `Results`, `Analysis Report`, `Node Probe`, `Analysis Case`).
  - Extract visible strings into a UI strings module for future localization; no runtime i18n framework in Phase 5.
  - Geometry descriptors and help/error/status text are Chinese.
- Bundle an OFL-licensed CJK font (Noto Sans SC, normal/regular + bold or one variable/regular fallback as selected during implementation) in `assets/fonts/`; register it as an egui fallback at startup. Keep monospace font for logs/raw IDs/numeric tables. Include the font license/attribution in `NOTICE`/assets license file.
- Theme support: `Dark` default, plus `Light` and `System`; persist theme preference. Both themes must satisfy text/background contrast >= 4.5:1 for normal text and keep semantic warning/error/success states distinguishable without color-only cues.
- Baseline **Design Tokens**:
  - spacing: `4`, `8`, `12`, `16`, `24` px; corner radius `4` / `6` / `8` px; border `1` px;
  - typography: body `13` px, small `11.5`/`12` px, section heading `14` px semibold, page heading `18` px, monospace `12` px; line height ~1.35;
  - dark: background `#10161D`, panel `#151D27`, surface `#1C2733`, elevated `#22303F`, border `#2E3D4D`, text `#E7EDF3`, muted `#9AA9B8`, accent `#4DA3FF`, success `#38C172`, warning `#F0AD4E`, error `#E05B5B`;
  - light: background `#F4F7FA`, panel `#FFFFFF`, surface `#EEF3F8`, border `#CBD5E1`, text `#17212B`, muted `#5F6F80`, accent `#1F6FEB`, success `#1B8A4B`, warning `#B7791F`, error `#C53B3B`;
  - focus ring: 2 px accent outline; primary button filled accent, secondary outlined, danger red outline/text; disabled state uses muted fill + explicit reason tooltip/banner.
- Component primitives live in a dedicated `ui` theme/component module and are used consistently by Start Screen, App Bar, Outline, Inspector, Drawer and Results.

### 10. Keyboard, focus and accessibility

- Shortcuts: `Mod+N` New, `Mod+O` Open, `Mod+S` Save, `Mod+Shift+S` Save As, `Mod+1..4` switch Workflow Steps, `F` Fit View, `Esc` close modal/cancel Viewport Target Pick.
- Every interactive control has an accessible name (egui `labelled_by`/accessible labels) and participates in keyboard focus order; visible focus ring in both themes.
- Status/severity/blocked/selected states are not encoded by color alone (icons/text/badges).
- Disabled buttons expose a visible reason through the Context Banner and tooltip; no action silently fails.

### 11. Persistence and packaging

- GUI preferences/recent cases stored under `~/Library/Application Support/rust-fem Pre-Post/` using JSON; no changes to `case.json`.
- Bundle resources for the three examples and CJK font via `cargo-packager` metadata; verify `Contents/Resources/` in packaged `.app`.
- Keep Gmsh external; `Generate Mesh`/CAD start flows surface the existing Gmsh Prerequisite guidance on missing CLI.
- Keep ad-hoc macOS Release packaging flow; update release notes/README examples so Start Screen/Example/STP paths are documented.
- No new GUI dependency beyond existing egui/eframe/rfd/serde stack unless a font/resource loader is needed; prefer `include_bytes!`/existing asset path.

## Testing Decisions

- Unit-level tests:
  - Workflow Step state/blockerness derivation from fixture `AppState`/`ProjectState` combinations;
  - Geometry Descriptor classification edge cases (bbox faces, near-tolerance, non-rectangular/internal fallback, 2D/3D);
  - recent-case store (max 8, dedupe, missing path pruning, clear) and preferences persistence using temp dirs;
  - Design Token theme selection and CJK font registration (font definitions contain fallback family; no missing glyph in a token render check where feasible).
- `egui_kittest` behavior tests (default, CPU-only):
  - Start Screen actions, recent cases, bundled Example copy/conflict handling, Start from CAD/Mesh with fake Gmsh and InlineJobRunner;
  - App Bar + Workflow Stepper navigation, step state/blockers, auto-advance, context banner, no hard locking;
  - Model Outline grouping/collapse/filter, Physical Group descriptors, Viewport Target Pick state transitions and group assignment, Drag/Click compatibility;
  - Diagnostics Drawer default collapsed/expand/filter/clear/jump, background progress display;
  - Results Display/Probe/Report sections, compact legend, Min/Max node selection and probe content;
  - Theme toggle, Chinese labels, keyboard shortcuts, accessible names, focus states, disabled reasons.
- Existing GUI contract/regression tests are migrated to the new accessible labels and layouts; all Phase 1–4 rejection contracts remain green.
- Existing core/CLI tests and independent `scripts/oracle/verify_oracle.py` must remain unchanged and pass; no solver or `case.json` serialization changes.
- Opt-in real-Gmsh `generate_contract` STP full-flow test remains passing (and now exercises bundled example files where applicable); opt-in GPU viewport smoke remains passing.
- No pixel-perfect golden screenshot CI gate in Phase 5; manual screenshot/packaged `.app` smoke checklist is updated and run before release.
- Packaged `.app` smoke must verify Start Screen, bundled examples present in Resources, CJK text renders, theme switch, and one full STP flow.

## Out of Scope

- GUI support for Phase 2 nonlinear materials, Phase 3 phase-field fracture, Phase 4B shell or Phase 4C contact; these remain CLI-only with safe rejection.
- Undo/Redo history for model editing, multi-document tabs, multi-window, macro/scripting or command palette.
- Mesh editing, material library management, custom unit conversion, model tree renaming/deleting Physical Groups, or editing `.msh` contents.
- New post-processing field calculations, animations, slices, iso-surfaces, vector arrows, report/PNG/VTU/JSON export from GUI.
- Ground grid/axis-plane editors, custom themes beyond Dark/Light/System, or token-level user theming.
- Gmsh bundling, new CAD format support, or solver/CLI contract changes.
- Pixel-perfect golden-image test gating.

## Further Notes

- Depends on the existing `AppState` command/state mode and viewport scene/picking seams; keep `ui` as a pure egui view over `AppState`.
- Update `GLOSSARY.md` terms and record the chosen workbench architecture in ADR 0013.
- Add CJK font license and example resource packaging notes to `NOTICE`/release documentation as applicable.
- Phase 5 starts from the v0.5.2 GUI baseline; all existing example operation guides and README example references should be updated after implementation.
