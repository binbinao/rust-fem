# 前端数据模型、求解器接口与持久化格式

Type: grilling
Status: resolved

## Question

设计桌面 GUI 的核心领域数据模型与求解器集成契约，并确定如何与现有 `rust-fem` 代码和 `case.json` 契约衔接：

- 项目状态模型如何表示 Mesh（节点/单元/物理组）、Material、Dirichlet、Surface Traction、Nodal Force、Body Force、Analysis Report/Results；如何统一 2D（PlaneStress/PlaneStrain）与 3D。
- GUI 与 `rust-fem` 的调用边界：将现有 solver/assembly/IO 抽成同进程 library/服务层（哪些公开 API/seam），还是复用 CLI + `case.json` 子进程；求解如何后台执行并汇报进度/错误。
- 持久化：`case.json` 的向后兼容扩展策略（新增字段如何保持旧文件可加载）、`.msh` 文件处理、相对路径解析，以及为何首版不引入独立项目文件（若发现需要可挑战该决定）。
- 输入校验规则如何在领域层建模（如物理组维度约束、Poisson ratio 范围、Jacobian 尺度 guard、节点/分量范围）。

产出：决策记录写入该 ticket 的 `## Answer`；被确认的领域术语更新到 `GLOSSARY.md`；不可逆的架构决策按 ADR 标准写入 `docs/adr/`。

## Answer

### 领域模型与引用
- 以 core 的 `Mesh` + `CaseConfig`（补齐 `Serialize`/`PartialEq` 等能力）作为 GUI 领域数据的唯一事实源；GUI 选中态、相机、dirty、后台求解状态等交互状态留在应用层，不建平行 `ProjectModel`。
- Boundary Conditions / Loads 与 `case.json` 的 flat 列表 1:1 映射（`dirichlet`、`surface_tractions`、`nodal_forces`、`body_force`），UI 树按类别分组；不引入命名 BC/Load Set。
- 单一全局 `Material`；`mesh.dim` 是唯一维度来源，决定合法 `ElasticityKind`（2D: `PlaneStress`/`PlaneStrain`；3D: `ThreeDimensional`）与自由度分量；2D 下禁用 z 分量输入并保持 z=0。
- 物理组引用采用 `PhysicalGroupRef { dimension: usize, tag: i32, name: Option<String> }`，按 `(dimension, tag)` 定位；序列化为 `case.json` 字符串时优先 `name`，无名则写 tag 字符串；读取按维度解析。节点引用统一为 `Mesh` 的 0-based 稠密索引，不引入 Gmsh 原始 node tag。

### 求解器 API 与校验
- 同进程 Rust library API（不走 CLI 子进程）：新增纯求解入口 `LinearStaticAnalysis::solve(&Mesh, &CaseConfig) -> FemResult<AnalysisResult>`，不读写文件；`AnalysisResult { report: AnalysisReport, u_full: Vec<f64>, reaction_forces: Vec<f64>, nodal_von_mises: Vec<f64> }`，Nodal von Mises 始终计算并返回（复用现有体积加权平均算法）。
- VTU/JSON 写出拆成独立 helper（CLI 或 GUI 显式导出时调用）；`write_vtu` 直接使用 `AnalysisResult::nodal_von_mises`，不重复计算；保留现有 `LinearStaticAnalysis::run` 作为兼容/CLI 便利封装（内部调用 `solve` + 按 cfg 写输出）。
- 新增集中校验入口 `validate(mesh, case) -> Vec<ValidationIssue>`（空 vec 表示合法），收集全部可静态检测的错误；`ValidationIssue` 包含稳定 `code` 枚举、`message`、`target`（定位到字段/节点/单元/物理组/Dirichlet/SurfaceTraction/NodalForce/BodyForce 等）与可选 `severity`（首版只产生 Error，预留 Warning）。
- 结构性规则（material 参数与 `mesh.dim` 兼容、Poisson 范围、2D z=0、物理组解析与维度、node/分量越界、值有限、约束冲突、无域单元等）走校验层；求解期才能确定的错误（Cholesky 奇异/`MissingConstraint`、残差/平衡失败、元素 Jacobian `det_j <= 1e-14`）由 solver 返回 `FemError` 并映射为带上下文的诊断；GUI 在编辑、Check 与求解前调用同一校验层。
- 后台执行：单个 `std::thread` + channel 执行同步 `solve`（不引入 async runtime）；UI 状态机 `Idle → Validating → Solving → Succeeded/Failed`；求解期间保持 UI 响应、禁用会修改输入的编辑并显示不确定进度；首版不提供求解中途取消。

### 持久化
- `case.json` + 引用的 `.msh` 为首版唯一项目格式；`CaseConfig` 及 `MaterialSpec`/`DirichletSpec`/`SurfaceTractionSpec`/`NodalForceSpec` 补齐 `Serialize`（保证 round-trip）；新增字段一律可选并 `#[serde(default)]`，未知字段继续忽略（不启用 `deny_unknown_fields`）；不把 UI 状态写入 `case.json`。
- 保存时 `mesh_path` / `output_vtu` / `output_json` 写为相对项目目录路径；加载沿用 `CaseConfig::from_file` 的相对路径解析；新增对称的 `save_to_file` helper 处理路径 rebase。

### 项目与网格状态边界
- 首版一次只打开一个 `Analysis Case`（单文档/单项目窗口）；新建/打开/关闭时若 dirty 提示保存确认；不支持多标签、多工况。
- GUI 中 `Mesh` 为只读快照：不支持手工增删节点/单元或修改连接关系；只能通过 CAD 导入 + Gmsh 网格生成或 `.msh` 导入整体替换；替换后旧节点/物理组引用不自动映射，由校验报告指出失效项。

### 术语与 ADR
- 领域术语见 `GLOSSARY.md`（Analysis Case、Mesh、Element、Cell、Physical Group、Material、Boundary Conditions、Loads、Surface Traction、Nodal Force、Body Force、Analysis Result、Analysis Report、Nodal von Mises）。
- ADR：[`docs/adr/0001-shared-core-model-same-process-api.md`](../../../docs/adr/0001-shared-core-model-same-process-api.md)、[`docs/adr/0002-case-json-single-project-format.md`](../../../docs/adr/0002-case-json-single-project-format.md)。
