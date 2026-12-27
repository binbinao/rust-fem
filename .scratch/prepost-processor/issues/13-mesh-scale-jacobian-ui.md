# 网格尺度约定与 Jacobian guard 的 UI 校验与提示

Type: grilling
Status: resolved
Blocked by: 07, 08, 10

## Question

基于 [Gmsh 集成架构与 CAD/网格流水线](./05-gmsh-architecture.md)、[首版端到端工作流与交互功能清单](./07-workflow-scope.md)、[后处理可视化映射与交互细化](./08-postprocessing.md)（结果显示按 SI 假定标注 m/Pa/N）与 [主界面布局与核心交互形态原型](./10-ui-prototype.md)（Classic CAE 布局），定案 UI 层的网格尺度约定与 `det_j <= 1e-14` Jacobian guard 校验/提示策略：

- **网格尺度/单位约定**：模型坐标与长度单位是否完全按用户输入的一致 SI 假定、不做单位换算；导入网格/CAD 与 `MeshSizeMax` 输入是否需要尺度提示或范围校验；`case.json` 是否保持不含任何尺度/单位元数据。
- **Jacobian guard 检查时机与归属**：`det_j <= 1e-14`（以及零长度边界/退化单元）由 solver 在求解期返回（如 `FemError::NegativeJacobian`），还是 `validate`/Check Model 预检（成本、是否遍历所有单元）；网格生成/导入后是否立即做几何/拓扑 lint（重复域单元、负体积、退化单元）或统一到 Check Model；严禁用 `abs(det_j)` 掩盖反向单元。
- **UI 诊断与定位**：错误如何映射为结构化 `Diagnostic`（元素类型、0-based 元素/节点索引、`det_j` 值与阈值、阶段）；首版是否在视口高亮/定位坏单元（节点/面拾取已有，单元拾取是否纳入首版）还是仅展示可操作错误消息与恢复建议（检查 CAD 几何、减小/调整网格尺寸、重新生成）。
- **与 Gmsh 失败路径的衔接**：Gmsh 非零退出/网格生成失败与本地校验发现的 Jacobian/重复域单元问题如何区分展示、是否保留已有网格与输入、修复后如何重试。

产出：决策记录写入该 ticket 的 `## Answer`；被确认的领域术语更新到 `GLOSSARY.md`；必要的不可逆决策按 ADR 标准写入 `docs/adr/`。

## Answer

### 网格尺度/单位约定
- 首版保持**一致 SI/metre 假定**：模型坐标与结果均按输入单位解释；界面沿用 ticket 08 的“按输入一致 SI 单位假定”小字；**不做单位换算/单位选择**；`case.json` 保持不含任何尺度/单位元数据。
- `MeshSizeMax`：留空 = Gmsh 默认 auto；填写时只要求有限且 > 0；不做任意绝对阈值拦截；导入/生成后在 Mesh/网格生成面板显示当前 **bbox 对角线长度** 与最大单元尺寸读数，帮助发现尺度异常。
- Jacobian/尺度问题诊断提供可操作提示（`det_j` 值、阈值 `1e-14`、检查几何或长度单位/重新生成网格）。

### 校验归属与时机
- `validate(mesh, case)`（Check Model / Solve 前）：
  - 遍历全部域单元在每个 Gauss 点的 `det_j`（沿用 `<= 1e-14` 阈值、**不取绝对值**），收集**所有**失败单元；
  - 检查重复域单元（ticket 05）；
  - 对 `surface_tractions` 引用的边界单元检查退化（零长度 `Line2` / 零面积 `Tri3`/`Quad4`）。
  - 全部进入 `ValidationIssue`，不 fail-fast。
- 保留 element kernel 内现有 guard 作为直接 library 调用防御（`!det_j.is_finite() || det_j <= 1e-14`）；求解期仍可返回 `FemError::NegativeJacobian` 等，但正常 GUI 流程在 Check/Solve 前即被 `validate` 阻止。
- **导入/生成网格后不自动跑完整 validate**（避免大网格加载被全量扫描拖慢）：仅做解析与结构检查；显示 info 日志（“Mesh loaded: N nodes / M elements — run Check Model”）；Check Model 或 Solve 才执行完整校验。
- 不改变 `det_j <= 1e-14` 阈值与 `abs(det_j)` 禁用规则；不自动修复/自动缩放网格。

### 诊断内容与单元引用
- 结构化诊断包含：稳定 `code`（如 `MESH_NEGATIVE_JACOBIAN`、`MESH_DEGENERATE_BOUNDARY`、`MESH_DUPLICATE_DOMAIN`）、severity、阶段（import/validate/solve）、`CellType`、**0-based 稠密域单元索引** + **`Cell.id`**、该单元 0-based 节点索引列表、`det_j` 值与阈值 `1e-14`（或边界长度/面积值）、可操作恢复提示。
- 保留 core `FemError::NegativeJacobian.element_id` 语义（当前为 `Cell.id`，由 `with_element_id(cell.id)` 设置，不是 0-based 稠密索引）不破坏已有测试/调用方；GUI 通过 `Cell.id` 映射补出 0-based 域单元索引、类型与节点列表，不依赖解析错误字符串。
- 边界退化尽量由 `validate` 产出结构化 `ValidationIssue`；直接调用 solver 的 `FemError::Mesh(String)`（如 `degenerate Line2 boundary edge ...` / `degenerate boundary face area ...`）作为兜底显示可读消息。
- 统一 0-based 节点/域单元索引并明确标注；`Cell.id` 单独称为 “cell id / Gmsh element tag”。

### 坏单元视口定位
- 首版**不做通用单元拾取/坏单元 3D 高亮**：诊断面板展示完整结构化元素信息即可；点击诊断不自动跳转/高亮 3D 单元；单元拾取、坏单元定位留给后续（ticket 08 结果探针限定节点级，ticket 10 选定 Classic CAE 原型也未包含单元选择）。

### Gmsh 失败路径 vs 本地校验问题的区分与恢复
- **Gmsh 任务失败**（NotFound、版本过低、非零退出、取消、转换/解析失败）：保留当前项目与已有网格；诊断含 stage/exit code/log tail；用户修正后重新发起生成/导入/转换。
- **本地网格校验问题**（Jacobian、退化边界、重复域单元）：网格已加载、输入保留；Solve 被阻止并聚焦诊断；用户查看问题后重新导入/重新生成网格（整体替换，旧引用不自动映射，旧引用失效由 validate 报告）；不提供自动修复。
- 两类问题用不同来源阶段与错误码区分；网格生成/导入成功后清除旧结果（stale）并记录 info 日志；可重试。

### 备注
- 本轮无新增领域术语，不新增 ADR（沿用既有 `det_j <= 1e-14` 规则与 ticket 04 的 `validate`/`Diagnostic` 决策）。
- 本 map 仅记录决策与需求；`validate` 预检实现、诊断文案与 mesh 面板的 bbox/尺寸读数由后续实现阶段落地。
