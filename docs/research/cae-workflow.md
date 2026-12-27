# Nastran / CAE 前端工作流基线调研

> 任务：调研主流 Nastran 前端（Patran、Femap、NX / Simcenter 3D Pre/Post）与开源 CAE 前后处理器（PrePoMax）的核心工作流与界面结构，为 rust-fem 桌面前后处理器首版（2D/3D 线性弹性）的工作流与交互设计提供参考。
>
> 调研日期：2026-12-27。以下每一条事实均附来源编号，来源清单见文末，访问方式/访问限制见「来源与取证说明」。

---

## 1. Nastran 桌面端典型工作流

### 1.1 MSC Patran（Hexagon）

**总体形态：以「Application 表单」为枢纽的 Action/Object/Method 工作流。** Patran 301 官方培训工作簿的静态分析课程给出了完整步骤，所有应用都通过主表单上的 Application 切换进入，并以 `Action / Object / Method` 三段式表单定义操作（例如 `Action: Create, Object: Isotropic, Method: Manual Input`）[S1][S4]。

典型顺序（静态分析）：

1. **新建数据库并选择分析代码**：`File/New Database` 创建 `.db`，在 `New Model Preference` 中选择 `Analysis Code: MSC/NASTRAN` 与公差档位 [S1][S4]。
2. **几何与网格**：`Geometry` 应用建面/体；`Finite Elements` 应用做 `Mesh Seed`、`Mesh`（选择单元拓扑如 Quad4/Quad8/Hex、Global Edge Length）；随后 `Equivalence` 合并重合节点，并用 `Verify → Element → Normals/Boundaries` 检查法向与自由边 [S1][S2]。
3. **材料**：`Materials` 应用 `Create / Isotropic / Manual Input`，输入材料名、`Constitutive Model: Linear Elastic`、`Elastic Modulus`、`Poisson's Ratio`；复杂材料通过 `Fields`（如随温度变化的表格场）驱动材料参数 [S1][S4]。
4. **单元属性**：`Properties` 应用创建属性集（如 `2D Shell`、`Solid`），选择材料名并输入厚度等几何/物理参数，再 `Select Members` 把属性指派给几何面或单元 [S1][S2]。
5. **载荷与边界条件（Loads/BCs）**：LBC 以**命名集合（LBC Set）**组织，例如 `Pressure1`、`disp_lf / disp_rt / disp_tp / disp_bt`。创建时选择 `Action: Create`，`Object: Pressure / Displacement / Force`，填写集合名与数值，通过 `Select Application Region...` 在视图里拾取几何或 FEM 实体（面/边/节点），可指定 `Geometry Filter` 为几何或有限元 [S1][S3]。载荷可引用时间/空间场（如 `Force` 使用由 PCL 函数定义的向量场 `Quadratic_load`）[S3]；载荷/边界条件集合还可按 Time Dependent 的 load case 组织 [S7]。
6. **分析设置与提交**：`Analysis` 应用 `Action: Analyze, Object: Entire Model, Method: Full Run`，在 `Solution Type` 选 `Linear Static`，设置 `Output Requests`（位移、单元应力、应变能等），并自动生成一个以 Load Case 命名的 `Subcase`（如 `Default`）[S1]。
7. **结果导入与浏览**：`Analysis → Read Output2` 把 `.op2` 模型与结果一起读入 [S5]。`Results` 应用提供两类后处理表单：
   - **Quick Plot**：用最少输入快速生成 `Deformation / Fringe / Marker(Vector)` 图；
   - **专用高级表单**：`Create → Deformation / Fringe / Marker`，可细调显示属性（`Show Undeformed`、`Deformation Scale Factor`、单元边显示）、按 `Select Result Case(s)`（如 `Load_Case.1.SC1`）和结果量（`Displacements, Translational` → `Y-Component`；`Stress, Tensor` → `Von Mises`）选择数据 [S5][S6]。
   - 结果范围与图例：默认按当前结果量 Min/Max 自动生成，也可手动创建 range（如 `Start=22000, End=1000`、15 个子区间）并 `Post Range to Viewport`；标签格式可切换为指数格式 [S6]。
   - 应力后处理明确区分 **Fringe（节点平均）** 与 **Element Fill（单元中心值）**，并可通过 `Averaging Definition` 控制 `Extrapolation: Average / Domain: None / All Entities` [S6]。
   - 其他能力：按 `Target Entities` 过滤单元（如 `Elm 1:20`）、把张量结果转换到局部坐标系（`Coordinate Transformation: CID`）、多 viewport 并排显示不同结果与不同 range、动画 [S6]。
8. **分组/列表**：`Groups` 与 `Lists` 用于按属性/命名组织几何与有限元实体，并在视口中只显示激活组 [S7]。

**现代 Patran 的树状入口**：Patran 2012 起引入 **Model Browser Tree（MBT）**，用于浏览和操作数据库实体（材料、属性、载荷、边界条件等）[S9]；Patran 2021.2 Reference Manual Part 1 第 12 章为 “Patran Model Browser Tree”，可查看树视图表单与操作 [S10]。Patran 2024.1 User Guide 仍以 `Materials` 应用作为材料定义入口（“A material model is a group of material properties that describe what your model is made of”）[S8]。

> **对 rust-fem 的启示**：Patran 的「命名集合（Set）+ 在视图里拾取区域 + 表单式属性输入」是载荷/边界条件最核心的交互范式；结果侧则是「结果工况（Result Case）→ 结果量/分量 → 显示样式（变形/云图/矢量）→ 范围/图例/平均方式」。

---

### 1.2 Siemens Femap（with Simcenter Nastran）

**总体形态：左侧 `Model Info` 树 + 多个可停靠面板（Dockable Panes）+ 底部状态栏托盘。** FEMAP 主窗口除菜单/工具栏/图形窗口外，核心是 Dockable Panes：`Model Info`（模型树）、`PostProcessing Toolbox`、`Data Table`、`Entity Editor`、`Messages`、`Charting` 等 [S11]。底部状态栏右侧提供快捷托盘，一键切换/创建 **当前 property、load set、constraint set、group、output set**，左侧显示节点/单元计数与命令提示 [S11][S18]。树中实体支持右键上下文菜单；`Data Table`、`Entity Editor`、`Model Info` 选中实体后均可弹出针对该类型的右键菜单 [S11]。

典型工作流：

1. **几何/网格**：直接建模或从 CAD 导入几何，再用 FEMAP 的网格工具生成曲线/面/体网格（支持手工、映射与自动网格划分）[S11] §1。
2. **材料与属性**：先创建材料（Isotropic 等，线性弹性输入 E、ν），再创建 **Property** 并把材料关联到属性，最后把属性指派给单元/几何——文档明确说明“属性必须引用材料，因此应先建材料再建属性”“几乎所有单元都必须引用一个属性” [S11] §5.5。
3. **载荷与约束**：Femap 中载荷与约束都是 **set-based**（按集合组织，可针对不同工况切换）[S11] §5.6。创建约束集后，可在 `Model → Constraint → Nodal` / `Nodal on Face` 中按 6 个 DOF 约束，或对几何点/线/面施加 fixed/pinned/no rotations；载荷分为 body/global（如加速度/重力）、nodal（力/力矩）、elemental（压力等）、geometry-based（点/线/面）四类，可直接施加到网格或几何，导出时再映射到节点/单元 [S11] §5.6。载荷/约束集合支持 Copy、Combine [S11] §5.6；官方 KB 进一步区分“把强制位移定义为 Load（SPCD，需同时有约束）或 Constraint（非零 SPC）”两种语义 [S16]。
4. **分析设置（Analysis Set Manager）**：通过 `Model → Analysis`（或 `Analyze`）打开 **Analysis Set Manager** 创建 analysis set，选择求解器（Simcenter Nastran 等）、分析类型与边界条件、输出请求 [S11] §8；新版 `Analysis Set` 在 `Model Info Tree` 的 `Analyses` 分支中，选中后 `Entity Editor` 显示 Title、Solver、Analysis Type、Results Destination、Portion of Model to Write 等字段 [S12]。官方教程以 4 步 Stress Wizard 演示「导入几何 → 施加约束 → 施加载荷 → Run this Model and Recover Answers」并在运行后提供应力/位移等值图与指定表面的反力求和（List Reaction Forces）[S11] §5.12。
5. **结果浏览**：
   - 求解按工况/模态/时间步分别保存在 **output set** 中，底部状态栏可直接切换当前 output set [S11] §4.2.5、§5.11。
   - 图形化后处理包括：Deformation、Contour/Criteria、Free Body、XY Plot；可在同一视图中叠加变形与云图，并可切换隐藏线等模型显示样式 [S11] §5.11。
   - `View Select` 提供 5 种变形类显示（Deform、Animate、Animate Multi-Set、Arrow、Trace）和 6 种云图类显示（Contour、Criteria（单元形心值）、Beam Diagram、IsoSurface、Section Cut、Arrow）[S11] §5.11.1。
   - **Select PostProcessing Data**（通过 `View → Select` 或右键 `Post Data`）统一选择：output set、变形向量、云图向量，并提供过滤下拉；`Vector Info` 给出 Max/Min 值及其发生的节点/单元 ID、分量/角点值与统计（Sum/Average 等）；可开启 Dynamic Max/Min 随切换向量自动刷新 [S11] §5.11.1。
   - 结果表格与图表：`Model Info` 树中的 Output Table 条目右键提供 `List`（输出到 Messages 面板）、`Send to Data Table`、`Chart`（发送到 Charting 面板）[S13][S14][S15]。
   - 结果组合：通过 `Model → Output → Process → Linear Combination` 选择 `Complete Output Sets` 合并 output set；对于 Von Mises 等不可线性组合的量，Femap 会用线性组合后的应力分量重新计算 [S17]。

> **对 rust-fem 的启示**：Femap 的「状态栏托盘始终显示/切换当前 property / load set / constraint set / output set」是解决“我现在在编辑哪个集合”的非常有效的全局状态指示；`Entity Editor` 作为选中实体的统一属性面板、`Data Table` 作为批量表格视图、`Messages` 作为求解/日志面板都值得借鉴。

---

### 1.3 Siemens NX / Simcenter 3D Pre/Post（Simcenter Nastran 前端）

> 注：NX Pre/Post 的现行官方名称为 **Simcenter 3D Pre/Post**，官方教程以 `Application → Pre/Post`、`Simulation Navigator` 和 Simcenter Nastran 为例 [S19][S22]。

**总体形态：`Simulation Navigator` 树 + 以 `.prt / .fem / .sim` 文件分离为核心的数据组织。** 官方文章说明：`.fem` 存节点、单元、连接、材料与单元属性；`.sim` 存载荷、边界条件与求解器/解设置，并且是 `Simulation Navigator` 的顶层条目，引用所有 FEM 文件；学名 `Idealized Part` 可选用于把仿真专用几何清理与设计几何分离 [S23]。

典型工作流：

1. **进入 Pre/Post 并创建 FEM 与 Simulation**：`File → Pre/Post`，在 `Simulation Navigator` 中 `New FEM and Simulation`；在弹出对话框中指定 `Solver: Simcenter Nastran`、`Analysis Type: Structural`、`Solution Type: SOL 101 Linear Statics`，生成 Solution 并保留默认设置 [S19]。
2. **导航器结构**：`Simulation Navigator` 中同时显示 SIM、FEM、Idealized Part 与 Part 节点；底部 `Simulation File View` 双击可在文件间切换 [S19]。
3. **网格与材料/属性（Collectors）**：`Home → Mesh` 创建 2D Mesh（如 `Type: CQUAD4`、`Element Size: 20mm`）[S20]；材料与厚度通过 `2D Collectors → ThinShell(n) → Edit` 选 `Choose Material`（Steel），再对网格 `Edit Mesh Associated Data → Thickness Source: Midsurface`，并可 `Plot Thickness Contour` 检查厚度分配 [S20]。热分析教程同样通过 `Manage Materials` 创建材料，并在创建网格时指定 `Destination Collector` 与材料 [S24]。
4. **载荷与约束（Loads and Conditions）**：在 `Home → Loads and Conditions` 分组中用 `Load Type` 下拉选载荷（如 `Gravity`：加速度 9810 mm/s²、方向 -ZC；`Force`：Magnitude and Direction 14715 N、方向 -ZC，Distribution 用 Geometric distribution），用 `Constraint Type` 下拉选 `Fixed Constraint` 并点选几何边 [S21]。载荷/约束施加在几何（边/面）或单元上，并可在树中查看收集器 [S21][S24]。
5. **求解与监视**：在 `Simulation Navigator` 选中 `Solution 1` → `Solve`；`Analysis Job Monitor` 报告分析完成后关闭信息窗口 [S22]。
6. **后处理**：展开 `Simulation Navigator` 的 `Results` → 双击 `Structural` 项 → 在 `Post Processing Navigator` 中双击结果：`Displacement – Nodal`（显示位移幅值，默认夸张变形以便观察）与 `Stress – Element-Nodal`（显示 von-Mises 应力）[S22]；另一篇官方 KB 教程也描述了展开 `Simulation Navigator` 的 `Results` → 双击 `Structural` → 在 `Post Processing Navigator` 中双击 `Displacement – Nodal` 的同一路径 [S26]。

> **对 rust-fem 的启示**：Simcenter 3D 用「Collector」把网格、材料、属性、厚度绑在一起，并在创建网格时直接选/建材料，减少“先建材料再回头指派”的来回；`Post Processing Navigator` 的“求解结果 → 结构结果 → 结果分量”两级树是被验证的结果导航方式。

---

## 2. 开源对照：PrePoMax（CalculiX 前后处理器）

**总体形态：三页签模型树直接驱动工作流。** PrePoMax 3.0.0 手册说明，模型树的三个页签决定软件工作流，且每个页签会激活对应的顶部工具栏菜单 [S18]：

1. **Geometry**：几何编辑与网格生成；
2. **FE Model**：分析前处理设置；
3. **Results**：后处理。

每个页签顶部都有**搜索栏**用于过滤几何/FE 模型/结果树 [S18]。

**标准工作流（手册第 3 章的 10 步）**[S18]：

1. `File → New` 新建模型，选择 **model space**（3D、2D Plane Stress、2D Plane Strain、2D Axisymmetric）与**单位制**（Unitless、m-kg-s、mm-ton-s、m-ton-s、in-lbf-s、in 等）；
2. `File → Import` 导入 CAD/STL 或网格（STEP 推荐；也可导入 `.inp`/`.msh` 等）；几何问题以黄色三角警告与紫色破边高亮提示；
3. 在 Geometry 页签配置 Mesh Setup 并 `Create Mesh`（无设置也可用默认参数生成）；
4. 网格成功后进入 FE Model 页签；
5. `Materials → Create` 定义材料并添加 Elasticity 等行为；
6. `Section → Create` 建立截面并赋予部件；Shell/Membrane/平面应力/平面应变需指定厚度；
7. 创建 Analysis Step（默认设置通常足够）；
8. 可选：Constraints、Contact、Initial conditions、Defined fields、Distribution、Amplitude；
9. 创建 Boundary Condition（BC）与 Load；
10. `Analysis-1 → Run` 提交求解，完成后从 `Analysis-1 → Results` 查看结果。

**前处理面板与交互惯例**：

- 两种等价入口：菜单栏/顶部工具栏，或直接在**模型树**中操作（右键菜单/双击）；高级功能仅在菜单栏 [S18]。
- 集合与表面可预先定义，也推荐直接在特征创建窗口内用选择工具拾取（按特征类型自动切换几何/网格选择）；支持节点集、单元集、Surfaces 供 BC/Load/约束复用 [S18]。
- 选择交互：左键选择/框选（仅完全包含在框内者被选中），`Shift` 加选、`Ctrl` 减选；中键点击任意位置设旋转中心；双击背景 Zoom to Fit；单击角落坐标轴进入法向/等轴测视图；支持触控板手势 [S18]。
- 树条目可重命名（`F2`）、拖拽排序、用右键菜单分组；可 `Deactivate` 部件/材料/步骤相关特征以排除出分析；右键可 Hide/Show [S18]。
- **单位换算输入**：带单位输入框可直接改单位（如 MPa → GPa）并在回车后换算回默认单位显示；多处支持以 `=` 开头的表达式（NCalc 库，`Ctrl+Space` 函数列表）[S18]。
- 颜色与符号：`Color Annotations` 可按材料、截面、BC、载荷、约束等给模型着色；BC/Load 有 `Color` 属性，工具栏可控制符号大小/颜色 [S18]。
- 侧边面板：Python Script Editor、**XY Plot**（最多 4 个子图，历史输出可右键 Add to Plot）、Advisor（交互式向导）[S18]。

**Step 容器内的 BC 与 Load**：

- BC 类型：`Fixed`（约束全部可用 DOF）；`Displacement/Rotation`（每个 DOF 可选 `Unconstrained / Fixed / Value`，可指定坐标系与 Amplitude）；`Temperature`/`Submodel` 等 [S18]。
- Load 类型包括：`Concentrated force`（F1/F2/F3，自动算幅值，可选坐标系统）、`Moment`、`Pressure`、`Surface traction`（F1/F2/F3）、`Gravity`、`Centrifugal` 等；公共字段为 `Name`、`Region`、数值/分量、可选坐标系/Amplitude、`Color`；支持 `Preview`/`Hide`/`Show`/`Propagate` [S18]。
- 分析前有一个 **Check Model**（只做输入检查、不计算）与 **Monitor**（显示求解器输出、进度/收敛曲线与 `.dat` 内容）[S18]。

**Results 页签（后处理）**：

- 结果树固定为三类容器 [S18]：
  - `Mesh`：Parts、Node sets、Element sets、Surfaces；
  - `Features`：Reference Points、Coordinate Systems；
  - `Results`：**Field outputs**（云图）与 **History outputs**（随时间/增量曲线）。
- Field Output 支持从已有结果派生子结果：`Limit`（RATIO/SAFETY FACTOR）、`Envelope`（跨帧 MAX/MIN/AVERAGE）、`Equation`、`Coordinate System Transform`，并带 `Filter 1/Filter 2`（None/Median/Average/Smooth）[S18]。
- History Output 可从场输出、方程、积分（线/面/体积）、合并历史、表格创建，并可导出 CSV [S18]。
- 结果工具栏提供：结果文件下拉（可同时打开多个 `.frd`）、**变形变量**、**变形比例类型**（Undeformed、True scale、Automatic、Automatic ×0.25/×0.5/×2/×5、User defined）、Factor、Undefined/Deformed/Color contours/Vector、显示未变形线框/实体、增量步切换（First/Prev/Next/Last + 下拉）、Animate [S18]。
- 图例/状态块：右键可改设置；颜色谱支持 Cool-warm、Rainbow、Turbo、Jet、Viridis、Plasma 等多种，离散/平滑模式，Min/Max 自动或手动并可在图例显示 [S18]。
- 查询：`Tools → Query → Vertex/Node` 可查看节点 ID、坐标及当前显示场量在该节点的值 [S18]。
- 结果区颜色标注：Part/Material/Section、BC/Load、Field Output 等均可按类别着色 [S18]。

---

## 3. 对 rust-fem 2D/3D 线性弹性首版最有价值的交互惯例、面板结构与数据展示

### 3.1 跨工具共同验证过的界面骨架

四家工具的界面都收敛到同一骨架（证据分别见 [S11]、[S18]、[S19]–[S22]、[S1]/[S9]）：

```
┌──────────────────────────────────────────────────────────────┐
│ 菜单/功能区（随当前阶段/选中对象变化）                         │
├────────────────┬───────────────────────────────┬─────────────┤
│ 左侧：模型/工况树 │ 中间：3D/2D 视口               │ 右侧：属性面板 │
│ - 网格/几何/区域  │ - 网格/几何显示                │ (Entity      │
│ - 材料/属性      │ - BC/载荷符号、颜色、高亮       │  Editor /    │
│ - 边界条件(集合) │ - 结果云图/变形/矢量/图例       │  Property    │
│ - 载荷(集合)     │ - 双击适配/坐标轴视图           │  表单)       │
│ - 工况/分析步    │                               │             │
│ - 结果(工况/分量) │                               │             │
├────────────────┴───────────────────────────────┴─────────────┤
│ 底部：消息/求解日志/数据表 + 状态栏（当前材料/BC集/载荷集/结果集） │
└──────────────────────────────────────────────────────────────┘
```

- Femap：`Model Info` 树 + `Entity Editor` / `Data Table` / `Messages` / `PostProcessing Toolbox` 可停靠面板 + 底部状态栏集合托盘 [S11]。
- PrePoMax：三页签模型树 + 顶部随页签变化的工具栏 + 视口 + 底部状态块/图例 + 侧边 XY Plot 等 [S18]。
- Simcenter 3D：`Simulation Navigator` + `Post Processing Navigator` + 功能区 `Loads and Conditions` / `Mesh` 分组 [S19]–[S22]。
- Patran：主表单 Application 切换 + 图形选择区 + 独立结果表单（Quick Plot / 高级表单）[S1][S5][S6]。

**建议**：首版采用「左树 + 中视口 + 右属性面板 + 底部消息/诊断」的四区布局；顶部功能区按左树选中的节点类别切换（Material / BC / Load / Analysis / Results）。左侧树可用**阶段页签**（类似 PrePoMax 的 Geometry / FE Model / Results；rust-fem 无内置几何建模，可设为 `Model` / `Analysis` / `Results` 三段）或在树内部用固定容器分组。鉴于首版只做 2D/3D 线性弹性且已有 Gmsh `.msh` 输入，`Model` 段聚焦「网格与物理组 → 材料 → 边界条件 → 载荷」，`Analysis` 段聚焦「求解设置 + 提交 + 诊断报告」，`Results` 段聚焦「工况/分量/显示」。

### 3.2 模型/工况树（Tree）的节点模型

综合 Femap `Model Info`（Materials、Properties、Loads、Constraints、Analyses、Output Sets）[S11]、PrePoMax（Materials/Sections/Steps/BCs/Loads/Results）[S18]、Simcenter 3D（SIM/FEM/Collectors）[S23][S20]，树应显式区分**定义（Definition）**与**工况（Case）**，并把「集合/命名区域」作为可复用的一等对象：

| 树节点 | 内容 | rust-fem 现有数据映射（`case.json` / `.msh`） | 参考惯例 |
|---|---|---|---|
| Mesh / Regions | 节点、单元、物理组（边界组与域组） | Gmsh 2.2 `.msh` 的 `$PhysicalNames` 与 `$Elements` physical tags；`domain_cells()` / `boundary_cells(tag)`（见 `README.md`、`src/mesh/gmsh.rs`） | PrePoMax `Mesh → Parts/Node sets/Element sets/Surfaces` [S18]；Simcenter 3D `Collectors` [S20] |
| Materials | 材料列表与参数 | `material: { youngs_modulus, poisson_ratio, kind }`，`kind ∈ {PlaneStress, PlaneStrain, ThreeDimensional}`（`src/io/config.rs`） | Patran `Materials` 应用 [S1][S8]；Femap 先 Materials 后 Properties [S11]；PrePoMax Materials + Section（厚度/模型空间）[S18] |
| Boundary Conditions（集合） | 按命名集合管理 Dirichlet 约束 | `dirichlet: [{ group | node, components, value }]`（按 physical group 或节点；`components` 0=x 1=y 2=z） | Patran 命名 LBC Set（`disp_lf` 等）[S1]；Femap Constraint Sets [S11][S16]；PrePoMax `BC → Fixed / Displacement-Rotation` [S18] |
| Loads（集合） | 面力/节点力/体力 | `surface_tractions: [{ group, traction:[tx,ty,tz] }]`、`nodal_forces: [{ node, force:[fx,fy,fz] }]`、`body_force:[bx,by,bz]` | Femap Load Sets 与 4 类载荷 [S11]；PrePoMax `Load → Concentrated force / Pressure / Surface traction` [S18]；Simcenter 3D `Loads and Conditions → Load Type` [S21] |
| Analysis / Case | 求解设置与提交入口 | `CaseConfig` + `LinearStaticAnalysis::run`（PlaneStress/Strain 仅配 2D 网格、ThreeDimensional 仅配 3D 网格） | Femap Analysis Set Manager [S11][S12]；PrePoMax Step + Analysis 菜单 [S18]；Simcenter 3D Solution（SOL 101）[S19] |
| Results | 结果工况 + 结果分量 + 显示设置 | `output_vtu`（位移向量 + 节点 von Mises 应力）、`output_json`（`u_full`、`reaction_sum`、`n_free_dof`）、`AnalysisReport` | Femap Output Sets + Select PostProcessing Data [S11]；PrePoMax Field Outputs + Results 工具栏 [S18]；Simcenter 3D Post Processing Navigator [S22] |

**关键惯例：**

- **命名集合/区域优先于“当前选择”**：Femap 的 Load Set / Constraint Set [S11]、Patran 的 LBC Set [S1]、Simcenter 3D 的 Collector/群组 [S20]、PrePoMax 的 Region + Node/Element Sets/Surfaces [S18] 都说明：用户希望“定义一次区域，多处复用”。rust-fem 的物理组（`$PhysicalNames`）天然是命名区域（`README.md` 的 group 解析规则），首版应把 **physical group 列表**做成可点选的“区域选择器”，而不是只给一个文本框输入组名。
- **集合与工况解耦**：Femap 把 constraint set、load set 作为独立集合，由 Analysis Set/Step 引用 [S11][S12]；PrePoMax 把 BC/Load 挂在 Step 容器下并支持 `Propagate` 到后续 step [S18]。首版即使只有单个 `case.json` 工况，也应在树中分别呈现 Materials / BC Set / Load Set / Analysis 节点，为后续多载荷工况（多 `CaseConfig`）留出清晰结构。
- **树中编辑/右键/隐藏/着色**：Femap `Model Info` 右键按实体类型给上下文菜单 [S11]；PrePoMax 支持 `F2` 重命名、拖拽排序、分组、Deactivate、Hide/Show、Color Annotations [S18]。首版至少应有：选中高亮（边界组/载荷组在视口中高亮显示）、Hide/Show、右键编辑/复制/删除、错误标记（如加载/边界组解析失败在树节点上显示警告图标，类似 PrePoMax 的黄色警告 [S18]）。

### 3.3 边界条件与载荷创建对话框

四家的 BC/Load 表单字段高度一致：

| 字段 | 各工具证据 | rust-fem 首版建议字段 |
|---|---|---|
| Name | PrePoMax `Name`、Patran New Set Name、Femap 集名 [S18][S1][S11] | 名称 + 自动唯一化 |
| Region/Application Region | PrePoMax `Region` + 选择工具 [S18]；Patran `Select Application Region`（Geometry/FEM 过滤）[S1]；Simcenter 3D 在视口直接点选边/面 [S20][S21] | 物理组下拉（boundary group）+ 视口拾取（点击组高亮）+ 可选节点输入/拾取 |
| Type | PrePoMax Fixed / Displacement-Rotation（U1/U2/U3）[S18]；Femap Nodal / on Face / geometry-based [S11]；Simcenter 3D Load Type / Constraint Type 下拉 [S21] | 约束：固定 / 给定位移；载荷：面力 / 节点力 / 体力 |
| Components / Magnitude | PrePoMax F1/F2/F3、U1/U2/U3 + Magnitude 自动计算 [S18]；Simcenter 3D Magnitude and Direction + Specify Vector [S21] | `components` 勾选 x/y/z + 数值；面力/节点力三分量向量；`value` 可按分量设为 0 或给定位移 |
| Coordinate system | PrePoMax `Coordinate system: Global or user-defined` [S18]；Femap 可约束在任意坐标系 [S11] | 首版全局笛卡尔；字段预留（只读显示 “Global”） |
| Color / Symbol | PrePoMax `Color` + 工具栏符号设置 [S18]；Femap/Simcenter 3D 以符号和颜色区分 BC/Load 并可在视口显示/隐藏 [S11][S21] | 每个约束/载荷条目分配颜色；视口绘制约束符号与载荷箭头（方向向量） |
| Preview / Hide / Show | PrePoMax `Preview/Hide/Show/Propagate` [S18]；Femap `Model, Load, Expand` 可把几何载荷展开成节点/单元值检查 [S11] | 载荷/约束符号在视口直接可见，可在树中隐藏/显示 |

**交互细节建议：**

- **拾取优先 + 列表兜底**：PrePoMax 默认在特征窗口内用选择工具点选，也可使用预先定义的 Node/Element Sets/Surfaces [S18]；Patran 用 `Select Application Region` 并可选 Geometry/FEM 过滤器 [S1]。rust-fem 首版可用「在视口点选边界组高亮并确认」为主，下拉选择 `$PhysicalNames` 组名为辅；对 `node` 类条目（`nodal_forces`、node 方式 `dirichlet`）提供“按节点 ID 输入 + 视口点选节点（显示 ID）”两种方式（PrePoMax 有 `Items` 显示节点/单元 ID 与 `Query→Vertex/Node` [S18]）。
- **Per-DOF 语义清晰**：PrePoMax 每个 DOF 是 `Unconstrained / Fixed / Value` 单选，且 Fixed 与 Value 不能在同一 BC 混用 [S18]；rust-fem `dirichlet` 的 `components` 列表 + `value` 可等价映射为“勾选 x/y/z + 指定值（默认 0）”；UI 应像 PrePoMax 一样显式显示未勾选分量 = 不受约束。
- **命名与验证反馈**：Patran/Femap 的分析都围绕命名集合与输出请求；rust-fem 在 `build_dirichlet_dofs` 已有组维度校验（非域组要求 `group_dim < mesh.dim`、拒绝整域组等，见 README）。界面上应在组选择时即标注该组是边界/点集，并在提交前复用这些校验错误（Check Model 类动作，PrePoMax 有 `Check Model` [S18]）。

### 3.4 结果浏览与数据展示

四家工具的后处理交互可归纳为一条“结果控制链”：

1. **选结果工况/步**（Patran `Select Result Case(s)` [S5]；Femap `output set` [S11]；PrePoMax 增量步下拉 [S18]；Simcenter 3D `Post Processing Navigator → Structural` [S22]）。
2. **选结果量与分量**（Patran `Deformation Result` / `Fringe Result` + `Quantity`（如 Y-Component、Von Mises）[S5][S6]；Femap `Select PostProcessing Data` 的 output set / deformation vector / contour vector + `Vector Info` [S11]；PrePoMax 结果工具栏的变形变量与 Field Outputs [S18]；Simcenter 3D `Displacement – Nodal` / `Stress – Element-Nodal` [S22]）。
3. **选显示样式**（Model + Undeformed/Deformed/Contour/Vector；Femap `View Select` 的 5 种变形样式 + 6 种云图样式 [S11]；PrePoMax 的 Undeformed/Deformed/Color contours/Vector、未变形线框/实体叠加 [S18]；Patran 的 Deformation/Fringe/Marker(Vector) [S5][S6]）。
4. **变形比例**：Patran 可调 `Deformation Scale Factor`（如 0.25）[S5]；Femap 有变形/动画显示 [S11]；PrePoMax 提供 `True scale / Automatic / Automatic×0.25…×5 / User defined` 档位 [S18]；Simcenter 3D 默认夸张变形便于观察 [S22]。→ 首版应提供「真实比例 / 自动放大 / 自定义倍数」切换，并在视口角落显示当前放大倍数。
5. **范围与图例**：Patran 可手动创建 range（Start/End/子区间数）、切换指数标签 [S6]；Femap `Contour Options` 控制云图类型和数据转换 [S11]；PrePoMax 图例可设色带、离散/平滑、Min/Max 自动或手动并显示极值、显隐图例 [S18]。→ 首版云图至少要有：色带、min/max 数值及单位、可选手动上下限、自动/手动极值标记、显隐开关。
6. **数值探针与极值定位**：Femap `Vector Info` 给出 Max/Min 及对应节点/单元 ID [S11]；PrePoMax `Query → Vertex/Node` 显示节点 ID、坐标与当前场量值；注释可显示 max/min 位置 [S18]；Patran 结果图例显示 `Max … @Node …`（Lesson 16 截图显示 `Max .0017 @Node 150`）[S5]。→ 首版点击/悬停节点应显示 `node id, (x,y,z), u, von Mises`；图例下方列出 `Max/Min @Node`。
7. **数据表与导出**：Femap 有 `Data Table`、`Messages`、`Charting` 面板，Output Table 右键 `List / Send to Data Table / Chart` [S11][S13]–[S15]；PrePoMax History Output 可导出 CSV，模型树表格数据可复制粘贴并 `Plot` 成曲线 [S18]。→ rust-fem 可把 `AnalysisReport`（`n_nodes, n_elements, n_total_dof, n_free_dof, relative_residual, equilibrium_rel_error, max_displacement_norm, reaction_sum`）与 `output_json` 的 `u_full` 展示为“报告表/数据表”，并支持导出。

**rust-fem 首版结果页建议（基于现有输出）：**

- 加载本次运行生成的 `.vtu`（已含 `Displacement` 3 分量与 `NodalVonMises`，见 `README.md` 与 `src/io/vtu.rs`）或直接引用内存结果；
- 结果量下拉：`位移幅值 | Ux | Uy | Uz | von Mises 应力`（2D 时隐藏 Uz/应力分量按 2D 语义）；
- 视口显示：网格（可选单元边）、可切换 Undeformed/Deformed、云图 + 图例（min/max、单位）、变形比例档位、可选矢量箭头（位移）；
- 探针：点击节点显示位移分量与 von Mises；极值标注；
- 诊断区：展示 `AnalysisReport` 的 `relative_residual`、`equilibrium_rel_error`、`reaction_sum`，提醒用户“求解已通过全局平衡检查”或给出失败原因（`FemError`）；
- 对载荷/约束显示：视口可叠加显示约束符号与载荷箭头（PrePoMax/Patran/Femap 均有颜色与符号体系 [S18][S1][S11]）。

### 3.5 数据展示与格式细节

- **数值格式**：PrePoMax 提供 General/Scientific 数字格式与有效位数设置 [S18]；Patran 结果标签可切换指数格式 [S6]。建议 rust-fem 统一在表格/图例提供「General / Scientific + 有效位数」设置。
- **单位**：PrePoMax 支持带单位输入框内单位换算并在默认单位显示 [S18]；rust-fem 目前使用 SI/metre 尺度（README 明确说明 micro/nano 尺度网格会触发 `det_j > 1e-14` 保护），首版应在界面上明确显示单位符号（如 `Pa`、`m`、`N`）并避免隐式换算，后续再引入 PrePoMax 式单位输入。
- **表格联动**：Femap `Data Table` / `Entity Editor`、PrePoMax 表格可复制粘贴并绘图 [S11][S18]。首版可用右侧属性网格编辑选中实体，底部 `Data Table` 显示全部 BC/Load 条目，支持复制。
- **搜索过滤**：PrePoMax 每个页签树顶部有搜索栏 [S18]；rust-fem 树节点较多（物理组、节点力）时可按名称/ID 过滤。
- **日志/监视器**：PrePoMax `Monitor` 显示求解器输出、进度与 `.dat` 内容 [S18]；Femap 有 `Messages` 与 `Analysis Monitor` 面板 [S11]。rust-fem 应将求解器 stdout/stderr 与 `AnalysisReport` 放在底部面板，并在运行中显示进度状态。

### 3.6 首版优先级建议（Must / Later）

| 优先级 | 内容 | 依据 |
|---|---|---|
| 必须（Must） | 左树（Mesh/物理组 → Material → BC 集 → Load 集 → Analysis）+ 右属性面板 + 底部消息/报告 | Femap/PrePoMax/Simcenter 3D 骨架 [S11][S18][S19] |
| 必须 | 物理组驱动区域选择（下拉 + 视口拾取高亮），支持 group 与 node 两种 Dirichlet/节点力目标 | Patran `Select Application Region` [S1]；PrePoMax Region/选择工具 [S18]；rust-fem `README.md` 组解析 |
| 必须 | Material 表单：E、ν、模型类型（PlaneStress/PlaneStrain/ThreeDimensional）+ 校验提示 | Patran Materials [S1]；PrePoMax Model space [S18]；`src/material/mod.rs` |
| 必须 | BC 表单：Fixed/Displacement、分量勾选、数值、颜色/符号；Load 表单：Surface traction / Nodal force / Body force 的分量输入与视口箭头 | PrePoMax BC/Load 表单 [S18]；Simcenter 3D Loads and Conditions [S21]；Femap Load/Constraint 类型 [S11] |
| 必须 | Check/Run 动作 + 求解日志 + `AnalysisReport` 诊断展示（残差、全局平衡、反力和） | PrePoMax Check Model/Monitor [S18]；Femap Stress Wizard Step 4 [S11]；rust-fem `AnalysisReport`（`README.md`） |
| 必须 | Results：结果量下拉（U/Von Mises）、Undeformed/Deformed/Contour、变形比例（真实/自动/自定义）、色带图例 min/max、节点探针、极值标注 | Femap Select PostProcessing Data [S11]；PrePoMax Results 工具栏 [S18]；Simcenter 3D Post Processing Navigator [S22]；Patran 结果范围/图例 [S5][S6] |
| 应该（Should） | 树节点右键编辑/复制/删除/显隐、F2 重命名、树搜索过滤、颜色标注（按材料/BC/Load） | PrePoMax [S18]；Femap 上下文菜单 [S11] |
| 应该 | Data Table / 属性网格批量查看 BC/Load；`AnalysisReport` 与节点结果导出 | Femap `Data Table`/`Entity Editor` [S11]；PrePoMax 表格/CSV [S18] |
| 应该 | 单位显示与格式（General/Scientific、有效位数） | PrePoMax 数字格式/单位换算 [S18]；Patran 标签格式 [S6] |
| 后续（Later） | 多载荷工况/多 CaseConfig 管理（BC 集、Load 集作为独立集合被多个 Analysis Case 引用） | Femap Load/Constraint Set + Analysis Set [S11][S12]；PrePoMax Steps [S18] |
| 后续 | 结果派生量（安全系数、包络、方程、坐标变换）、XY 曲线/History 输出、动画、截面显示 | PrePoMax Field/History Output [S18]；Femap Contour Options/Section Cut [S11]；Patran 多 viewport/动画 [S6] |
| 后续 | 几何缺陷/网格编辑（当前输入为 Gmsh `.msh`，可由外部 Gmsh 完成） | PrePoMax Geometry 页签 [S18]；Simcenter 3D Pre/Post geometry 步骤 [S19] |

### 3.7 特别提醒（与 rust-fem 现有约束的对齐）

- 当前 `case.json` 只有单个材料、单组 `dirichlet / surface_tractions / nodal_forces / body_force`（`src/io/config.rs`）。界面的树结构和内部模型应把 **边界条件集合** 与 **载荷集合** 做成独立可命名对象，即便首版序列化仍落为单个 `case.json`，也避免未来引入多工况时重构 UI。
- `dirichlet` 的 `components` 是“受约束分量列表”，`value` 默认 0；与 PrePoMax 的 per-DOF `Unconstrained/Fixed/Value` 可以一一对应，但注意不要允许同一 `dirichlet` 条目里同时表达“固定”和“非零值”的冲突（`value` 是单值；若需不同分量不同值，应拆成多个条目，或在 UI 中明确限制并校验）。[S18] 也提示 PrePoMax 不允许同一条 BC 的不同 DOF 混用 Fixed 与 Value。
- `nodal_forces` 和 node 方式的 `dirichlet` 使用 0-based 节点索引（`README.md`、`src/io/config.rs`）；视口拾取显示节点 ID 时必须提示 0-based 约定（PrePoMax 默认显示/输入 1-based ID [S18]，这是常见混淆点）。
- 2D 模型仅允许 `PlaneStress` / `PlaneStrain`，3D 模型仅允许 `ThreeDimensional`；加载校验应像“Check Model”一样在提交前给出明确错误（`FemError::Config`），而非求解失败后再报。
- 材料参数目前是单材料；如后续增加多材料/多部件，可借鉴 PrePoMax 的 Materials + Section 及 Simcenter 3D 的 Collector 模式（网格/几何创建时绑定材料/属性/厚度）[S18][S20]。

---

## 4. 来源与取证说明

**Patran：** Hexagon PDC 的 Patran 2024.1 / 2021.x PDF 对自动化下载返回 403，本次 Patran 具体操作细节取证自可公开访问的 **MSC Patran 301 Exercise Workbook（Release 7.5）** 官方培训教材镜像（KIT SCC），以及 Hexagon 文档索引中可见的目录/摘要（2024.1 User Guide、2021.2 Reference Manual Part 1、2012 Release Guide）。PrePoMax 3.0.0 手册为官方 PDF；Femap 取证自 Siemens **FEMAP User Guide Version 11.3**（studylib 镜像）以及 Siemens 官方 What's New / KB / 帮助页面；Simcenter 3D Pre/Post 取证自 Siemens 官方 KB 教程与静态帮助页。所有链接访问日期均为 2026-12-27。

| 编号 | 来源 | URL |
|---|---|---|
| S1 | MSC/PATRAN 301 Exercise Workbook Release 7.5 — Lesson 14 Analysis Set-up of a Static Analysis | https://www.scc.kit.edu/scc/sw/msc/Pat301/Lesson14_AnalysisSetup_plate.pdf |
| S2 | MSC/PATRAN 301 Exercise Workbook Release 7.5 — Lesson 09 Verification and Property Assignment | https://www.scc.kit.edu/scc/sw/msc/Pat301/Lesson09_Verification_Optimization_and_Properties.pdf |
| S3 | MSC/PATRAN 301 Exercise Workbook Release 7.5 — Lesson 11 Loads and Boundary Conditions on a 3-D Clevis | https://www.scc.kit.edu/scc/sw/msc/Pat301/Lesson11_Loads_and_BCs_on_a_3d_clevis.pdf |
| S4 | MSC/PATRAN 301 Exercise Workbook Release 7.5 — Lesson 12 Material Property Definition | https://www.scc.kit.edu/scc/sw/msc/Pat301/Lesson12_Material_Property_Definition.pdf |
| S5 | MSC/PATRAN 301 Exercise Workbook Release 7.5 — Lesson 16 Post Processing of Displacement Results | https://www.scc.kit.edu/scc/sw/msc/Pat301/Lesson16_Post_processing_of_displacement_results.pdf |
| S6 | MSC/PATRAN 301 Exercise Workbook Release 7.5 — Lesson 17 Post Processing of Stress Results With Results | https://www.scc.kit.edu/scc/sw/msc/Pat301/Lesson17_Post_processing_of_stress_results.pdf |
| S7 | MSC/PATRAN 301 Exercise Workbook Release 7.5 — Lesson 15 Using Groups and Lists；Lesson 10 Spatial and Temporal Variation of Loads | https://www.scc.kit.edu/scc/sw/msc/Pat301/pat301.html |
| S8 | Hexagon Patran 2024.1 User Guide（章节/摘要经文档索引可见：Materials application、Chapter 6 Defining Materials in the Model 等） | https://documentation-be.hexagon.com/bundle/Patran_2024.1_User_Guide/raw/resource/enus/Patran_2024.1_User_Guide.pdf |
| S9 | Hexagon Simcompanion — Patran 2012 Release Guide（Model Browser Tree 条目） | https://simcompanion.hexagon.com/customers/s/article/patran-2012-release-guide--doc10126 |
| S10 | Hexagon Patran 2021.2 Reference Manual Part 1 Basic Functions — Chapter 12 Patran Model Browser Tree | https://help-be.hexagonmi.com/bundle/Patran_2021.2_Reference_Manual_Part_1_Basic_Functions/raw/resource/enus/Patran_2021.2_Reference_Manual_Part_1_Basic_Functions.pdf |
| S11 | Siemens PLM — FEMAP User Guide Version 11.3（2016，Siemens 官方手册；studylib 镜像全文） | https://studylib.net/doc/27190335/femap-user-guide |
| S12 | Siemens — Simcenter Femap 2401 What's New（官方发布说明 PDF，ATA Engineering 镜像） | https://www.ata-e.com/wp-content/uploads/2024/11/ATA_Femap_WhatsNew2401.pdf |
| S13 | Siemens Docs — Femap 2606 Help: PostProcessing | https://docs.sw.siemens.com/documentation/external/PL20260116595479118/en-US/femap_help/xid2051178/xid2210395.html |
| S14 | Siemens Docs — Femap 2606 Help: Model Info Tree Enhancements | https://docs.sw.siemens.com/documentation/external/PL20260116595479118/en-US/femap_help/xid2051178/tzq5006701294292.html |
| S15 | Siemens Docs — Femap 2606 Help: Visualization - Charting, Data Table, Listing | https://docs.sw.siemens.com/documentation/external/PL20260116595479118/en-US/femap_help/xid2051178/myn5461935084373.html |
| S16 | Siemens Support KB000111706 — Applying an enforced displacement load in Femap | https://support.sw.siemens.com/en-US/okba/KB000111706_EN_US/Applying-an-enforced-displacement-load-in-Femap/index.html |
| S17 | Siemens Support KB000219063 — How to combine Von Mises stresses in Femap | https://support.sw.siemens.com/en-US/okba/KB000219063_EN_US/How-to-combine-Von-Mises-stresses-in-Femap/index.html |
| S18 | PrePoMax 3.0.0 Manual（Jakub Michalski, Ihor Rokach, Matej Borovinšek，2026-11-04） | https://prepomax.fs.um.si/wp-content/uploads/2026/11/PrePoMax-v3.0.0-manual.pdf |
| S19 | Siemens Support KB000049907 — Linear Statics – Overhead Crane Analysis - Part 1 - Geometry Preparation | https://support.sw.siemens.com/en-US/okba/KB000049907_EN_US/Linear-Statics-Overhead-Crane-Analysis-Part-1-Geometry-Preparation/index.html |
| S20 | Siemens Support KB000049957 — Linear Statics – Overhead Crane Analysis - Part 2 - Mesh | https://support.sw.siemens.com/en-US/okba/KB000049957_EN_US/Linear-Statics-Overhead-Crane-Analysis-Part-2-Mesh/index.html |
| S21 | Siemens Support KB000049958 — Linear Statics – Overhead Crane Analysis - Part 3 - Apply Loads and Boundary condition | https://support.sw.siemens.com/en-US/okba/KB000049958_EN_US/Linear-Statics-Overhead-Crane-Analysis-Part-3-Apply-Loads-and-Boundary-condition/index.html |
| S22 | Siemens Support KB000049959 — Linear Statics – Overhead Crane Analysis - Part 4 - Solve and Postprocess | https://support.sw.siemens.com/en-US/okba/KB000049959_EN_US/Linear-Statics-Overhead-Crane-Analysis-Part-4-Solve-and-Postprocess/index.html |
| S23 | Siemens Support KB000049956 — Simcenter 3D Files and Modeling Approach for Finite Element Analysis | https://support.sw.siemens.com/en-US/okba/KB000049956_EN_US/Simcenter-3D-Files-and-Modeling-Approach-for-Finite-Element-Analysis/index.html |
| S24 | Siemens Docs — Simcenter 3D Tutorials: Thermal analysis of a PCB with a chip（Pre/Post 界面与流程示例） | https://docs.sw.siemens.com/documentation/external/PL20190701133928562/en-US/sc3d_2019_1_tutorials/content/default/1.0/sc3d_2019_1_tutorials/en_US/tutorials_prepost/tutorials_prepost/thermal_analysis_of_a_pcb_with_a_chip.html |
| S25 | rust-fem 仓库：`README.md`、`src/io/config.rs`、`src/mesh/gmsh.rs`、`src/io/vtu.rs`（本调研基线提交 `e0db1e4`） | 本仓库工作区内文件 |
| S26 | Siemens Support KB000121475 — Assembly FEM Bridge Analysis in Simcenter 3D - Part 10 - Postprocess the results | https://support.sw.siemens.com/en-US/okba/KB000121475_EN_US/Assembly-FEM-Bridge-Analysis-in-Simcenter-3D-Part-10-Postprocess-the-results/index.html |
