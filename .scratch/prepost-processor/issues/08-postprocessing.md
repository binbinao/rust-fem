# 后处理可视化映射与交互细化

Type: grilling
Status: resolved
Blocked by: 04

## Question

基于 [前端数据模型、求解器接口与持久化格式](./04-data-model-solver.md) 的模型结论，细化首版结果可视化数据契约与交互：

- `AnalysisResult`（`report`、`u_full`、`reaction_forces`、`nodal_von_mises`）映射到 GUI：节点位移、变形缩放、节点 von Mises 应力云图（体积加权平均约定）、色标范围与单位显示；`.vtu` / `output_json` 仅作为导出/验证产物，不作为 GUI 输入。
- 2D（PlaneStress/PlaneStrain）与 3D 结果的显示差异、色标/数值拾取（节点/单元）的交互要求。
- 求解结果缺失、部分失败或数据不完整时的处理；首版明确只做静态变形 + von Mises 云图 + 色标/数值查看。
- 该可视化映射的验证方式（可对照现有 VTU/JSON 测试产物）。

产出：决策记录写入该 ticket 的 `## Answer`；被确认的领域术语更新到 `GLOSSARY.md`。

## Answer

### 结果量、变形与缩放
- 标量字段下拉：`Displacement Magnitude`、`Ux`、`Uy`、`Uz`（仅 3D）、`Nodal von Mises`（直接使用 `AnalysisResult::nodal_von_mises` 节点值，不重算、不做单元值或额外平均）；不提供其他应力/应变分量、矢量箭头、张量、动画、切片等。
- 变形几何：`x_def = x + scale * u`，`u` 取自 node-interleaved `u_full`（2D x/y，3D x/y/z）；提供 `Undeformed` / `Deformed` 切换（默认 `Deformed`），首版不做未变形线框叠加。
- 缩放模式：`True (1.0)`、`Auto`、`Custom`（用户输入倍率）；`Auto` 规则 `scale = 0.1 * bbox_diagonal / max_disp_norm`（`max_disp_norm == 0` 时取 `1.0`）；当前有效倍率显示在 Results 面板；切换字段不改变缩放模式。
- 结果字段只在 Results 视图生效；2D/3D 字段列表按 `mesh.dim` 过滤（2D 不含 `Uz`）。

### 色标、图例与单位
- 当前字段节点值线性色标；默认自动范围 `[field.min, field.max]`；允许手动 min/max 并提供“重置自动”按钮；首版单一连续色带（蓝→青→黄→红），不提供对数刻度、离散分段、多色图切换。
- 图例（Results 面板/视口角落，可折叠）显示字段名、当前 min/max 数值、色带；同时列出全局 `Max/Min` 及对应 0-based 节点索引。
- 单位沿用仓库 solver 文档 SI/metre 约定：位移 `m`、von Mises `Pa`、反力 `N`；不做单位换算、不提供单位切换；界面小字注明“按输入一致 SI 单位假定”。
- 数值格式采用自适应有效位数/科学计数法；首版不在 Results 面板单独提供数字格式设置。

### `AnalysisReport` 与 `reaction_forces`
- `AnalysisReport`（`n_nodes`、`n_elements`、`n_total_dof`、`n_free_dof`、`relative_residual`、`equilibrium_rel_error`、`max_displacement_norm`、`reaction_sum`）在 `Results` 摘要表格展示，并作为求解成功摘要显示在 `Analysis` 节点/状态区；不写入 `case.json`，重开项目后为空（ticket 07）。
- `reaction_forces` 不做空间矢量/箭头渲染（矢量显示 Out of scope）；节点探针显示选中节点的反力分量（约束节点非零、自由节点为 0）。

### 缺失、过期与不完整结果
- 无结果状态（未求解或模型修改后，ticket 07 已清除旧结果）：`Results` 树显示“尚未求解/需重新求解”，视口只显示网格/模型，Results 控件禁用；不读取 `.vtu`/`output_json` 作为回退输入，始终只消费内存 `AnalysisResult`。
- 求解失败不产生部分结果（`FemError` 全有或全无）；保留输入并显示诊断，不保留旧结果。
- 渲染前完整性守卫：`u_full.len() == n_nodes * mesh.dim`、`nodal_von_mises.len() == n_nodes`、`reaction_forces.len() == n_nodes * mesh.dim`、`report.n_nodes == mesh.nodes.len()`、`report.n_elements == mesh.domain_cells().len()`、所有结果值有限；任一不满足则显示 Error 诊断并拒绝渲染该结果（不 panic、不部分绘制）。
- `.vtu` / `output_json` 仅作为 CLI/导出/测试验证产物（由 `write_vtu`/JSON helper 产生），GUI 不解析它们。

### 2D/3D 显示差异与节点拾取/探针
- **2D**（`mesh.dim == 2`）：结果字段不含 `Uz`；位移幅值与分量仅 x/y；变形仅在 XY 内（保留节点原 z）；默认顶视/适配 XY；`reaction_forces` 长度 `n_nodes * 2`，探针仅显示 x/y 分量。`PlaneStress` 与 `PlaneStrain` 的 GUI 映射一致，Nodal von Mises 直接使用 solver 返回的 `nodal_von_mises`（`PlaneStrain` 的 `szz` 已由 solver 计入），GUI 不重算、不区分显示逻辑。
- **3D**：字段含 `Uz`，显示 x/y/z 分量与三维变形；`reaction_forces` 长度 `n_nodes * 3`，探针显示 x/y/z。
- **拾取与探针**：Results 视图只提供**节点级**数值查看（无单元中心/积分点值，因 `AnalysisResult` 只有节点值）；沿用视口 CPU 拾取机制，点击节点附近（屏幕容差内）选中最近节点，或点击 `Max/Min` 图例项定位对应节点；选中节点高亮并显示 0-based 节点索引、原始坐标、位移分量与幅值、Nodal von Mises、反力分量；点击空白清除选择；不提供框选/多节点表格/单元探针。

### 验证方式
- 纯映射逻辑单元测试（不依赖 GPU/窗口）：`u_full` node-interleaved 索引与 2D/3D 分量、位移幅值与 Ux/Uy/Uz 提取、Nodal von Mises 直接透传、`x_def = x + scale*u`（True/Auto/Custom、零位移、2D z 保持）、min/max 与对应 0-based 节点索引、节点探针值与反力分量、完整性守卫（长度/有限性不匹配返回 Error 诊断）。
- 与现有输出交叉验证：对现有基准/夹具算例（如拉伸/悬臂/`lame_cylinder`）运行 `LinearStaticAnalysis::solve`，用 `write_vtu` 与 JSON helper 生成参考产物，在测试中解析并断言 `AnalysisResult` 的 `u_full`/`nodal_von_mises` 与 VTU `Displacement`/`NodalVonMises`、JSON `u_full` 数值一致；派生字段（位移幅值、自动缩放因子等）用手算/解析解校验。
- GUI 交互与视觉：`egui_kittest` 覆盖 Results 面板控件逻辑（字段切换、缩放模式、手动范围/重置、探针显示）；wgpu 截图/视觉回归按后续 GUI 测试策略（依赖 UI 原型）补充，不阻塞本 ticket 的映射正确性验收。
