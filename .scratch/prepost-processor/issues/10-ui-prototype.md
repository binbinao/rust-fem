# 主界面布局与核心交互形态原型

Type: prototype
Status: resolved
Blocked by: 06, 07

## Question

基于 [GUI 技术栈、3D 视口与应用架构定案](./06-gui-architecture.md) 与 [首版端到端工作流与交互功能清单](./07-workflow-scope.md)，构建一次性（throwaway）UI 原型回答“首版主界面应该长什么样、核心交互如何运作”：

- 主窗口布局：模型树/工况面板、3D 视口、属性/载荷编辑区、求解/结果面板的组织。
- 核心交互：物理组/节点选择与高亮、材料/边界条件/载荷编辑、变形云图与色标显示。
- 记录用户可感知的取舍与验证结论；prototype 作为 primary source 保留在 main 之外的 `prototype/<name>` branch，implementation issue 指向它（本 ticket 仅验证，不产出生产代码）。

产出：原型结论写入该 ticket 的 `## Answer`，并链接 prototype branch/asset。

## Answer

### Verdict
用户选定 **Variant A — Classic CAE** 作为首版主界面布局：四区固定布局（顶部 menu + toolbar、左侧单树 `Model`/`Analysis`/`Results`/Physical Groups、中间 3D 视口 + 左下角 color legend、右侧常驻 Inspector、底部 Diagnostics / Log）。它与 ticket 07 已定的单树四区方向一致，编辑表单与诊断始终可见，在 1440×900 下视口仍保持主导面积。

- **Prototype branch（primary source）**：`prototype/ui-layout`，commit `e07b6ec`（三变体实现）+ `4ed4082`（selection verdict）。
- **主文件**：`prototype/ui/index.html`（单文件、无外部依赖，可直接 `open`）、`prototype/ui/README.md`。
- **预览方式**：检出 branch 后 `open prototype/ui/index.html`；`?variant=A|B|C` 切换，底部浮动 switcher 或键盘 ←/→（输入框聚焦时不拦截）。
- 本 ticket 仅做一次性原型，未改 production code / `crates/rust-fem-gui`（后续实现需用 egui/wgpu 重新实现，不直接搬运 HTML/CSS）。

### 探索的三个变体
| 变体 | 布局与主 affordance | 观察到的取舍 |
| --- | --- | --- |
| **A · Classic CAE**（胜出） | 左树 + 3D 视口 + 右侧常驻 Inspector + 底部 Diagnostics | 符合既有四区基线与 CAE 心智模型；表单/诊断常驻；Inspector 宽度限制宽表格。 |
| **B · Viewport-first** | 紧凑 outline + 最大化视口 + 悬浮控制/图例/节点探针 + on-demand slide-over Inspector + log drawer | 视口最突出、结果审查体验好；slide-over 打开会遮挡右侧视口控制，编辑需先打开面板。 |
| **C · Bottom-dock workbench** | 左树 + 视口 + 底部 tabs（Properties / Results / Diagnostics），Results 为三栏紧凑卡片 | 适合宽表格/多列结果；占用垂直视口高度，900px 高度下树需滚动。 |

### 已验证的核心交互（内存态原型，不接真实后端）
- 单树选择 `Mesh` / `Material` / `Boundary Conditions` / `Loads` / `Body Force` / `Analysis Case` / `Results` 与物理组行；物理组选中高亮对应面（隐藏面虚线轮廓）；组面板显示位置、维度、tag、绑定的 BC/load、边界单元数。
- 视口节点拾取：0-based 节点索引、坐标、位移分量与幅值、Nodal von Mises、反力分量、当前场值；B 中为浮动 probe 卡片，A/C 中显示在 Inspector/dock。
- 材料/BC/Surface Traction/Body Force 编辑：模型输入变更后立即清除旧 `AnalysisResult`（`Needs re-solve` + 视口 stale overlay + 诊断日志）。
- `Check Model` 显示校验问题；无效输入阻止 `Solve`；有效输入 `Solve` 走 `Solving…` → `Solved` 并显示 `AnalysisReport`。
- Results：字段切换（位移幅值/Ux/Uy/Uz/Nodal von Mises）、`Deformed`/`Undeformed`、缩放 `Auto`/`True`/`Custom`（含自定义倍率）、手动 min/max 色标范围 + 重置自动、Min/Max 节点定位。
- C 的 dock tabs、B 的 slide-over / log drawer、URL `?variant=` 持久化与键盘切换（输入控件聚焦时不拦截）。

### 验证与迭代
- 无头 Google Chrome（Playwright，使用本机安装的 Chrome）在 `file://`、1440×900 下运行：**28/28 交互断言通过，0 console/page error**。
- 视觉检查中修复 3 个问题：浅色面板图例白底白字、B 重复渲染 probe 卡片、C Results 底部单列过宽（改为三栏紧凑卡片网格）；修复后重跑检查并重新检查 A/B/C 及 B slide-over 截图。
- 用户可感知取舍：A 保住了常驻编辑面板，但 Viewport-first 的 probe 卡片与 C 的平铺 BC/load 表格作为后续可选增强记录在 `prototype/ui/README.md`，不纳入首版。

### 风险 / 备注
- 原型面向布局与交互形态，不含真实求解器、Gmsh、文件 IO 或 egui/wgpu 渲染；示例数据为演示用 cantilever beam（385 nodes / 1200 Tet4，非 ticket 09 实际生成的网格）。
- 原型节点/面高亮和云图是 SVG 示意；生产实现仍需在 `crates/rust-fem-gui` 的 `viewport`/`ui`/`app` 模块中按 ticket 06/08 的实际渲染与拾取方案重建。
