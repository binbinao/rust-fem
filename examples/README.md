# `examples` 案例索引

本目录包含可直接运行和验证的 `rust-fem` 示例。每个案例目录都提供：

- `case.json`：求解配置（材料、边界条件、载荷、输出路径；Phase 2 非线性案例另含 `material.model` 与可选 `nonlinear` 求解控制块；Phase 3 相场断裂案例在 `LinearElastic` 材料上另含顶层 `fracture` 配置块与 `nonlinear` 载荷步/交错求解控制块；Phase 4B 壳分析案例含 `material.kind = "Shell"` 与顶层 `shell` 厚度/压力配置块；Phase 4C 接触案例另含顶层 `contact.pairs` 显式主/从边界物理组接触对与 `nonlinear` 载荷步控制块）
- `mesh.msh`（STP 案例为 `plate.msh` / `box.msh`）：已提交的 Gmsh 2.2 ASCII 网格
- `mesh.geo` 或 `*.stp`：网格重新生成脚本或 STEP/STP 导入几何
- `README.md`：英文案例说明与预期结果
- `操作说明.md`：中文逐步操作指引（Phase 5 中文 Pre/Post Workbench 与 CLI 说明）

## 桌面 GUI（Phase 5 Pre/Post Workbench）

- **启动**：在仓库根目录执行 `cargo run --release --locked -p rust-fem-gui`，或打开打包的 `/Applications/rust-fem Pre-Post.app`。窗口默认 1280×800（最小 1024×700），界面为中文优先，保留 `Mesh`、`Material`、`Boundary Conditions`、`Loads`、`Dirichlet`、`Surface Traction`、`Nodal Force`、`Body Force`、`Check Model`、`Solve`、`Results`、`Analysis Report`、`Node Probe`、`Analysis Case` 等规范英文术语；右上角主题按钮在 `深色 → 浅色 → 跟随系统` 间切换并持久化。
- **Start Screen**：未打开 Analysis Case 时显示 `新建 Analysis Case`、`打开 Analysis Case`、`打开示例`、`从 CAD / Mesh 开始…`、最近案例（最多 8 项，可 `清除最近案例`）、Gmsh 外部前提状态（只读、不阻塞）与版本/帮助提示。
- **Bundled Example（内置示例）**：`cantilever_q4`、`stp_plate_2d`、`stp_box_3d` 随 macOS `.app` 打包在 `Contents/Resources/examples/`（`cargo packager --release -p rust-fem-gui`）。`打开示例` 会先把示例复制到 `~/Documents/rust-fem/examples/<name>` 再打开其中 `case.json`；目标目录已存在时可选择 `打开已有副本` / `重新复制` / `取消`，应用包内资源不会被修改。
- **从 CAD / Mesh 开始**：引导式弹窗依次选择新 `case.json` 路径、输入 `.stp`/`.step`/`.brep`/`.geo`/`.msh`；CAD 输入可填写 `MeshSizeMax`（留空 = Gmsh 自动），`.msh` 输入跳过该项；点击 `开始` 后走现有后台 Mesh 生成/导入流程。成功后 CAD 输入打开新工程并进入 `Setup`（选中 `Material`），`.msh` 输入进入 `Mesh`；失败保留干净空工程并给出结构化诊断。缺少 Gmsh 时提示 `brew install gmsh` 或 `RUST_FEM_GMSH`。
- **Workflow Stepper 与布局**：顶部 App Bar 显示 Analysis Case 名称、`已保存`/`未保存`、非阻塞四步流程条 `Mesh → Setup → Solve → Results`、`保存` 与主题切换；当前步骤操作栏仅显示主/次操作（Mesh: `生成 Mesh`/`导入 Mesh`；Setup: `Check Model`；Solve: `Solve`/`Check Model`）。左侧 Model Outline 按阶段分组并可折叠；右侧 Inspector 上下文编辑 Material、Boundary Conditions、Loads、Body Force 与 Results；底部 Diagnostics Drawer 默认折叠（32 px），可展开、按 `全部`/`错误`/`警告`/`信息` 筛选、`清除`并跳转到诊断目标；阻塞原因显示在上下文横幅并可点击定位。
- **Physical Group 与视口拾取**：Physical Group 行同时显示原始名称与只读 Geometry Descriptor，例如 `curve_4 · 左侧边 (x≈0) (dim 1, tag 4)`、`surface_5 · 底面 (z≈0) (dim 2, tag 5)`；不贴合 Mesh 包围盒边界的组回退为质心描述。按名称/Geometry Descriptor/dim/tag 筛选。在 Dirichlet 或 Surface Traction Inspector 点击 `从视口拾取` 后，仅维度兼容（`mesh.dim - 1`）的边界组可在视口点选，不兼容组置灰，`Esc` 取消；点击兼容边界即填入目标组并退出拾取模式。
- **Results 与视口导航**：Results 检查器含状态横幅与可折叠的 `显示`（结果字段、变形/未变形、缩放模式、自定义缩放、有效缩放、颜色范围、手动 min/max、`重置自动`）、`探针`（`Node Probe`）与 `Analysis Report`；左下角紧凑图例含字段/单位、色带、min/max、变形缩放与 `Min 节点`/`Max 节点`。视口右上角提供 `适配`（`F`）、3D `前视`/`顶视`/`右视`/`等轴测`（2D 为 `XY` 重置）、可点击 Orientation Gizmo 以及 2D 比例尺/XY 轴；保留拖动旋转、右键/中键平移、滚轮缩放、变形网格与节点拾取。
- **快捷键**：`Mod+N` 新建、`Mod+O` 打开、`Mod+S` 保存、`Mod+Shift+S` 另存为、`Mod+1..4` 切换 `Mesh`/`Setup`/`Solve`/`Results`、`F` 适配视图、`Esc` 关闭弹窗/取消视口拾取/取消删除确认。偏好与最近案例分别保存在 `~/Library/Application Support/rust-fem Pre-Post/preferences.json` 与 `recent.json`。
- **仅 CLI**：Phase 2 非线性、Phase 3 相场断裂、Phase 4B 壳与 Phase 4C 接触仍为 CLI-only；GUI 打开对应 `case.json` 会在修改当前工程或写文件前给出中文诊断并安全拒绝。GUI 不导出 VTU/JSON。

| 案例 | 维度 / 材料 / 单元 | 文件 |
|---|---|---|
| 2D Q4 悬臂梁（线性，内置示例） | 2D `PlaneStress` / `LinearElastic` / Quad4 | [README.md](cantilever_q4/README.md) · [操作说明.md](cantilever_q4/操作说明.md) |
| 3D Hex8 悬臂梁（线性） | 3D `ThreeDimensional` / `LinearElastic` / Hex8 | [README.md](cantilever_3d/README.md) · [操作说明.md](cantilever_3d/操作说明.md) |
| 3D 浅拱屈曲模态演示（线性） | 3D `ThreeDimensional` / `LinearElastic` / Tet4（固定两端 + 向下体力，GUI 可打开） | [README.md](shallow_arch_buckling_3d/README.md) · [操作说明.md](shallow_arch_buckling_3d/操作说明.md) |
| 2D STP 导入全流程（线性，内置示例） | 2D `PlaneStress` / `LinearElastic` / Tri3（GUI `生成 Mesh` 从 STP 生成） | [README.md](stp_plate_2d/README.md) · [操作说明.md](stp_plate_2d/操作说明.md) |
| 3D STP 导入全流程（线性，内置示例） | 3D `ThreeDimensional` / `LinearElastic` / Tet4（GUI `生成 Mesh` 从 STP 生成） | [README.md](stp_box_3d/README.md) · [操作说明.md](stp_box_3d/操作说明.md) |
| 2D Q4 塑性悬臂梁 | 2D `PlaneStrain` / `J2Plasticity` / Quad4（越过屈服） | [README.md](cantilever_plastic_2d/README.md) · [操作说明.md](cantilever_plastic_2d/操作说明.md) |
| 3D Hex8 超弹性块 | 3D `ThreeDimensional` / `NeoHookean` / Hex8（大变形） | [README.md](block_hyperelastic_3d/README.md) · [操作说明.md](block_hyperelastic_3d/操作说明.md) |
| 2D Q4 单边缺口拉伸（SENT，相场断裂） | 2D `PlaneStrain` / `LinearElastic` + `PhaseFieldAT2` / Quad4 | [README.md](sent_phase_field_2d/README.md) · [操作说明.md](sent_phase_field_2d/操作说明.md) |
| 3D Hex8 缺口块（相场断裂） | 3D `ThreeDimensional` / `LinearElastic` + `PhaseFieldAT2` / Hex8 | [README.md](notched_block_phase_field_3d/README.md) · [操作说明.md](notched_block_phase_field_3d/操作说明.md) |
 | 3D 坐标 Q4 四边简支壳板（线性壳，MITC4） | 2D 曲面网格（3D 参考坐标）/ `Shell` / `LinearElastic` / Quad4 MITC4（6 DOF/node） | [README.md](shell_plate_quad4/README.md) · [操作说明.md](shell_plate_quad4/操作说明.md) |
| 2D 双块接触压缩（罚函数 NTS 接触） | 2D `PlaneStrain` / `LinearElastic` / Quad4（自动罚刚度） | [README.md](contact_compression_2d/README.md) · [操作说明.md](contact_compression_2d/操作说明.md) |
| 3D 双块接触压缩（罚函数 NTS 接触） | 3D `ThreeDimensional` / `LinearElastic` / Hex8（显式罚刚度） | [README.md](contact_compression_3d/README.md) · [操作说明.md](contact_compression_3d/操作说明.md) |

> 打开示例工程（含 Start Screen 的 `打开示例` 复制到 `~/Documents/rust-fem/examples/<name>` 后再打开）不需要本机安装 Gmsh；只有重新生成网格（`mesh.geo`）、从 STP/BREP/.geo 执行 `生成 Mesh` / `从 CAD / Mesh 开始…`、或导入/转换其他 Gmsh 4.x/二进制/CAD 网格时才需要外部 Gmsh CLI >= 4.0。STP 示例的 `plate.msh` / `box.msh` 与 `case.json` 已提交，可直接打开或运行 CLI；如用其他 Gmsh 版本重新生成 STP 网格，OCC 实体 tag 可能变化，请按几何位置（可借助 Physical Group 的 Geometry Descriptor 与 `从视口拾取`）重新选择物理组并同步 `case.json`。
>
> Phase 2 的非线性示例（`cantilever_plastic_2d`、`block_hyperelastic_3d`）与 Phase 3 的相场断裂示例（`sent_phase_field_2d`、`notched_block_phase_field_3d`）请使用 CLI 运行：桌面 GUI 仅支持线性弹性分析，打开含 `J2Plasticity` / `NeoHookean` 或顶层 `fracture` 配置块的 `case.json` 时会给出中文诊断并保持当前工程不变（Phase 3 明确提示 Phase-Field Fracture 仅支持 `rust-fem` CLI）。
>
> Phase 3 示例的 `mesh.msh` 已包含初始裂纹 `Physical Group`（2D 为物理曲线 `crack`，3D 为内部物理曲面 `crack`），直接运行不需要本机 Gmsh。
>
 > Phase 4B 的壳分析示例（`shell_plate_quad4`）同样仅支持 CLI：桌面 GUI 打开含 `material.kind = "Shell"` 或顶层 `shell` 配置块的 `case.json` 会在修改当前工程或写入文件之前给出中文诊断并安全拒绝（提示壳分析仅支持 `rust-fem` CLI）。壳分析 v1 仅支持线性小变形 Quad4 MITC4 平坦面片壳、6 DOF/node、单层各向同性常厚度、`nodal_forces` 与 `shell.pressure` 载荷；不支持 Tri3/翘曲壳、几何非线性、复合材料、壳-实体耦合、壳接触/相场断裂与壳应力合力输出。直接运行示例不需要本机 Gmsh。
>
> Phase 4C 的接触示例（`contact_compression_2d`、`contact_compression_3d`）仅支持 CLI：桌面 GUI 打开含顶层 `contact` 配置块的 `case.json` 会在修改当前工程或写入文件之前给出中文诊断并安全拒绝（提示接触分析仅支持 `rust-fem` CLI）。接触 v1 仅支持小应变、无摩擦、小滑动的罚函数节点-线段/面（NTS）接触与显式主/从边界物理组接触对，支持 `LinearElastic` 与 `J2Plasticity`（`PlaneStrain`/`ThreeDimensional`）；不支持摩擦/粘滑、有限滑动、自接触/自动配对、Neo-Hookean、相场断裂、壳接触、J2 `PlaneStress` 接触以及 Lagrange/ALM/mortar 接触。示例 `mesh.msh` 已提交，直接运行不需要本机 Gmsh。
