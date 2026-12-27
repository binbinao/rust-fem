# 首版端到端工作流与交互功能清单

Type: grilling
Status: resolved
Blocked by: 03

## Question

基于 [Nastran/CAE 前端工作流基线调研](./03-cae-workflow-research.md) 与已确认的首版范围，敲定首版端到端用户工作流与功能清单：

- 从新建/打开项目到查看结果的完整步骤：CAD 导入与 Gmsh 网格生成 / `.msh` 导入、模型树/物理组呈现、材料与边界条件/载荷编辑、求解前校验、提交求解、结果查看。
- 首版必须实现的交互与明确不做的交互（对照 Out of scope）；2D 与 3D 场景如何在工作流中统一或区分。
- 物理组/节点选择与边界条件、载荷编辑的具体约束与反馈（例如维度不匹配、只读网格 vs 可重建网格、未定义材料/约束提示）。

产出：决策记录写入该 ticket 的 `## Answer`；被确认的领域术语更新到 `GLOSSARY.md`。

## Answer

### 主界面骨架与模型树
- 四区布局：左侧模型树（单棵树，常驻顶级分区 `Model`、`Analysis`、`Results`，不做阶段页签切换）、中间 3D 视口、右侧上下文属性/编辑面板、底部可折叠诊断/日志面板（ticket 06 已定）。
- 树结构：`Model` 下 `Mesh`（维度、节点/单元数、只读标记、物理组列表）、`Material`、`Boundary Conditions`（flat 列表）、`Loads`（`Surface Tractions` / `Nodal Forces` / `Body Force`）；`Analysis` 下 Case 状态、Check/Solve 触发与校验摘要；`Results` 显示结果状态与结果入口（具体后处理控件由 [后处理可视化映射与交互细化](./08-postprocessing.md) 决定）。
- 选中树或视口实体时右侧面板显示对应编辑表单。
- 首版不做 Ribbon/功能区、可停靠多面板、多视口；命令入口为窗口内 `MenuBar` + 面板按钮 + 树右键菜单。

### 新建/打开/导入/保存项目流程
- 菜单命令沿用 `Analysis Case` 术语：`New Analysis Case`、`Open Analysis Case`、`Save`/`Save As`；不引入独立 `Project` 领域对象，“项目目录”指 `case.json` 所在目录。
- `New Analysis Case`：立即用 `rfd` 选择/确认 `case.json` 保存路径（确定项目目录），内存中为草稿态（可尚无 mesh/material，不写无效 `case.json`）。
- `Open`：选择 `case.json`，读取配置并加载其相对 `mesh_path` 引用的网格；缺失或解析失败则报错并保持当前项目不变；若 `mesh_path` 为 4.x/二进制 `.msh`，经 Gmsh Adapter 转换后解析（不覆盖原文件）。
- 网格获取两条路径：
  - `Import Mesh (.msh)`：2.2 ASCII 直接解析，4.x/二进制经 Gmsh Adapter 转 2.2 后解析；成功后把 2.2 `.msh` 复制/保存到项目目录（目标已存在时询问覆盖）并把 `mesh_path` 设为项目内相对路径；失败保持原网格。
  - `Import CAD / .geo → Generate Mesh`：选择 STEP/STP、IGES/IGS、BREP 或 `.geo`，输入全局最大单元尺寸（默认 auto），后台经 Gmsh Adapter 生成 2.2 `.msh` 到项目目录（如 `<case_stem>.msh`），成功后替换只读 `Mesh`。
- `Save`（`Cmd/Ctrl+S`）在 mesh 存在且 material 已定义后写出 `case.json`（相对路径），否则禁用并提示缺失项；`Save As` 沿用 ticket 04 的路径 rebase。
- `Mesh` 只读、整体替换；重新导入/生成成功后才替换网格，失败/取消保持原网格与配置；替换后旧物理组/节点引用不自动映射，由校验报告指出失效项（ticket 04/05）。

### 2D / 3D 统一工作流与维度约束
- 不设独立的 2D/3D 模式页面；同一工作流与面板，维度相关控件由 `mesh.dim` 驱动：
  - `Material.kind`：2D 仅 `PlaneStress`/`PlaneStrain`（默认 `PlaneStress`）；3D 仅 `ThreeDimensional`。
  - 向量/分量输入（Dirichlet 分量、Surface Traction、Nodal Force、Body Force）在 2D 下隐藏/禁用 z 分量并强制 `z = 0`；3D 显示 x/y/z。
  - 2D 视口对 XY 平面自动适配包围盒并默认顶视/适合视图，交互与 3D 一致（旋转/缩放/平移）。
- 无网格时维度相关控件禁用并提示“先导入或生成网格”；更换网格维度（2D ↔ 3D）后不自动改写已填数值，由校验报告提示需修正的 Material kind 与 z 分量。

### Material 初始状态与表单
- 新项目导入/生成网格后 `Material` 初始未定义（草稿态 `Option<MaterialSpec>`，树节点警告图标，E/ν 为空）；`kind` 按 `mesh.dim` 预选（2D `PlaneStress`，3D `ThreeDimensional`）。
- 表单规则：`kind` 选项受 `mesh.dim` 限制；E 有限且 > 0；ν 有限且满足对应 kind 范围；错误即时显示在字段旁。
- Material 未定义或无效时阻止 `Save`/`Check`/`Solve` 并提示缺失项；打开已有 `case.json` 时带已有材料可编辑。
- 首版不做材料库/预设、单位换算、表达式输入、按区域多材料（单一全局 `Material`，ticket 04 已定）。

### Boundary Conditions / Loads 编辑与选择约束
- flat 列表，无命名集合；列表项用自动显示标签（如 `Dirichlet #1`，不持久化）。
- **Boundary Conditions（Dirichlet）**：`group` 与 `node` 二选一（对应 core schema）；`group` 下拉列出 `dimension < mesh.dim` 的物理组（边框维优先，展示 dim/tag/name）；`node` 支持 0-based 节点索引输入或视口拾取；分量复选框（2D 仅 x/y，3D x/y/z）至少选一；`value` 单值默认 0 应用到所有勾选分量（需不同值则建多条）；可增/改/删。
- **Surface Tractions**：仅允许 `dimension == mesh.dim - 1` 边界物理组（下拉或视口拾取边界单元 → 映射到 `PhysicalGroupRef` 并高亮同组）；三分量 `[tx,ty,tz]`（2D z 隐藏/强制 0）；可增/改/删。
- **Nodal Forces**：单个 0-based 节点索引/视口拾取 + 三方向量（2D z 隐藏/强制 0）；可增/改/删。
- **Body Force**：单一全局向量字段（2D z 隐藏/强制 0），默认 `[0,0,0]`。
- 视口拾取：单击边界单元选中其物理组并高亮同组边界单元；单击节点选中并显示 0-based 节点索引；拾取结果可直接应用到当前编辑表单；不提供多选批量操作。
- 校验与反馈：行内即时校验数值/分量；完整规则（组存在性与维度、节点/分量越界、约束冲突、2D z 非零等）由 Check/Solve 前的 `validate` 覆盖；失效引用（如网格替换后旧组不存在）在对应列表项与树节点显示错误标记并阻止求解。
- 首版不提供命名 set、复制/粘贴/多选批量编辑、坐标系选择（恒为全局坐标）、符号颜色自定义。

### Check / Solve / Results 流程与反馈
- `Check Model`：执行完整校验（mesh 存在、material 已定义、`validate(mesh, case)` 全部 `ValidationIssue`）；问题显示在底部诊断面板并在树节点/列表项标警告图标；点击诊断项跳转对应树节点/实体；只校验不求解。
- `Solve`：先自动执行相同校验；存在 Error 时阻止求解并聚焦首条错误；通过后启动 ticket 04 的后台求解，禁用模型输入编辑、显示不确定进度；成功保存 `AnalysisResult` 并使 `Results` 可用，失败显示结构化诊断并保留输入。
- 结果失效规则：任何模型输入变更（mesh 替换、material、BC、载荷）成功后立即清除旧 `AnalysisResult`，`Results` 显示“尚未求解/需重新求解”；结果不持久化到 `case.json`，重新打开项目后 Results 为空，需重新求解。
- GUI 求解只在内存产生 `AnalysisResult`，不因 `case.json` 的 `output_vtu`/`output_json` 自动写文件（这些字段随配置原样保留供 CLI 使用）；首版不做 GUI 的 VTU/JSON/报告/图片导出动作。
- 求解成功后 `Results` 节点出现本次结果入口并默认显示结果视图；具体结果量/显示样式/探针等后处理交互由 [后处理可视化映射与交互细化](./08-postprocessing.md) 定案。
