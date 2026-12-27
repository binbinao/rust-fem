# UI Layout Prototype (throwaway)

> **PROTOTYPE — do not merge into `main`.** Primary source for ticket 10
> 「主界面布局与核心交互形态原型」 (`.scratch/prepost-processor/issues/10-ui-prototype.md`).
> Lives only on branch `prototype/ui-layout`.

Three variants of the rust-fem pre/post-processor main window, switchable via `?variant=A|B|C`, on the throwaway route `prototype/ui/index.html`.

## Run

No build, server, or external dependencies. From a checkout of this branch:

```bash
open prototype/ui/index.html
# or with an explicit variant:
open 'prototype/ui/index.html?variant=B'
```

Open with `?variant=A`, `?variant=B`, or `?variant=C`. The floating bottom bar
cycles variants (←/→ buttons or keyboard ←/→ when focus is not in an input).
The bar is prototype chrome and is hidden when `PROTOTYPE_MODE` is false
(path contains `/dist/` or `/build/`); the whole file stays off `main`.

## The three variants

| Variant | Name | Layout / primary affordance | Trade-offs |
| --- | --- | --- | --- |
| **A** | Classic CAE | Fixed four-zone layout: menu + toolbar, single left tree (`Model` / `Analysis` / `Results` / physical groups), center 3D viewport with bottom-left legend, persistent right `Inspector` (results controls, material/BC/load forms, node probe), full-width bottom `Diagnostics / Log`. | Familiar CAE mental model; persistent forms and tree never hide the viewport; matches the four-zone baseline in ticket 07. Less visual focus on results; inspector width constrains wide tables. |
| **B** | Viewport-first | Thin command bar; compact left outline (same single tree); maximised viewport with floating display-control pill, legend overlay, and node-probe overlay; right slide-over inspector only on demand; slim status bar with expandable log drawer. | Best viewport/result focus; overlays risk covering the viewport and need discoverability for editing; slide-over covers the right viewport chrome when open. |
| **C** | Bottom-dock workbench | Tree + viewport on top; full-width bottom dock with tabs `Properties` / `Results` / `Diagnostics`. Properties tab pairs the selected-item editor with flat BC/load table; Results tab is a 3-column compact card grid (Display / Legend / AnalysisReport). | Best for wide tables and widescreen tabular editing; consumes vertical viewport height; tree can scroll for lower physical groups at 900px height. |

## Prototyped interactions (in-memory, no backend)

- Single tree selection (`Mesh`, `Material`, `Boundary Conditions`, `Loads`, `Body Force`, `Analysis Case`, `Results`) plus physical group rows and visible viewport faces.
- Physical-group selection highlights the corresponding face (visible faces solid + selected stroke; hidden faces dashed outline); group panel shows position, dimension, tag, bound BC/load, boundary triangle count.
- Node selection by clicking a viewport node: 0-based node index, coordinates, displacement components and magnitude, Nodal von Mises, reaction components (zero for free nodes), current field value. In B this is a floating probe card; in A/C it is the inspector/dock panel.
- Material edit (`E`, `ν`), BC edit (group, x/y/z component checkboxes, value), Surface Traction vector/group, Body Force vector. Changing any model input clears the result (`Needs re-solve`), shows the "Results cleared" overlay, and logs a diagnostic.
- `Check Model` validates current inputs and logs all issues (e.g. `E <= 0`, out-of-range `ν`, missing components); `Solve` is blocked when validation fails and otherwise transitions `Solving…` → `Solved` with `AnalysisReport` values.
- Results controls: scalar field (`Displacement Magnitude`, `Ux`, `Uy`, `Uz`, `Nodal von Mises`), `Deformed`/`Undeformed`, deformation scale (`Auto` / `True (1.0)` / `Custom`), manual min/max color range + reset auto, legend with Min/Max node buttons.
- Variant C dock tabs, Variant B slide-over inspector and log drawer, URL `?variant=` persistence and keyboard switching (ignored while an input/textarea/select/contenteditable is focused).

## Verification notes

Verified in headless Google Chrome (Playwright, installed Chrome executable) on
`file://.../prototype/ui/index.html` at 1440×900:

- 28 interaction assertions passed across A/B/C; zero console or page errors.
- Checked: variant switcher buttons/keyboard/URL, group highlight, node probe,
  field switch, Auto/True/Custom scale, custom scale input, invalid E inline
  validation, stale overlay, Check diagnostics, blocked Solve, valid Solve
  recovery, keyboard guard inside inputs, B slide-over/drawer, C dock tabs.
- Visual review of screenshots caught and fixed three issues: light-panel
  legend contrast (white-on-white text), duplicated B probe overlay, and the
  overly wide single-column C Results dock (replaced with a 3-column compact
  card grid). Final screenshots were re-taken for A, B, C and B inspector-open.

## Verdict (2026-12-27)

**User-selected winner: A — Classic CAE.**

Why A: it matches the already-decided four-zone layout in ticket 07, keeps the
single tree, context inspector and diagnostics permanently visible, and passed
all 28 interaction checks cleanly. The viewport still gets the dominant area at
1440×900, with the color legend as a small overlay.

Deferred steals (recorded, not part of the chosen first-version layout):

- from B: floating node-probe card and overlay display controls could be added
  later for narrow windows / results-heavy review;
- from C: the flat BC/load table in a bottom dock is a strong option if wide
  load tables become a primary workflow, but it costs viewport height.

Final capture is recorded in ticket 10 (`.scratch/prepost-processor/issues/10-ui-prototype.md`).
