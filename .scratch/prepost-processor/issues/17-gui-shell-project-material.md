# 17: GUI 工作区、Classic CAE 外壳与 Analysis Case 打开/保存/Material 编辑

**What to build:** 用户可以启动桌面 Pre/Post Processor，在选定的 Classic CAE 四区布局中新建/打开/保存单个 Analysis Case、处理 dirty 确认，并编辑单一全局 Material；打开 case 时网格经后台任务加载并显示 Mesh 摘要与物理组列表。分析/结果工作区在后续 tickets 完成前保持预留。

**Blocked by:** 15 — 核心纯求解 API、AnalysisResult 与 case.json 序列化

**Status:** resolved

验收标准：

- [ ] 根 Cargo 配置增加 workspace，新增 binary crate `rust-fem-gui`（path 依赖根 crate）；根 crate 保持 GUI-free/Gmsh-free。
- [ ] 应用启动后显示 Classic CAE 四区布局：顶部窗口内菜单栏 + 工具栏，左侧单树（常驻 `Model` / `Analysis` / `Results` 分区），中间预留 3D 视口区，右侧常驻 Inspector，底部可折叠 Diagnostics / Log；术语使用 Analysis Case / Mesh / Material 等领域词汇。
- [ ] 支持 `New Analysis Case`（选定 `case.json` 保存路径，草稿态不写无效文件）、`Open Analysis Case`（相对 `mesh_path` 加载，失败保持当前项目不变，网格加载经 `jobs` 后台任务）、`Save`（快捷键；仅 Mesh 存在且 Material 有效时可写，相对路径）与 `Save As`（路径 rebase）。
- [ ] dirty 状态在新建/打开/关闭时触发模态保存确认；单文档窗口；不允许多标签/多工况；`case.json` 不写入 UI 状态。
- [ ] Material 初始为新项目草稿态（未定义阻止 Save/Check/Solve 并显示树警告）；支持 E/ν 编辑与即时校验（E 有限且 >0、ν 按 kind 范围）、`mesh.dim` 驱动的 `ElasticityKind`（2D 仅 PlaneStress/PlaneStrain，3D 仅 ThreeDimensional）；打开已有 case 时可编辑已有材料；2D 的 z 分量输入隐藏/强制为 0。
- [ ] 文件对话框经 `rfd` 接入真实 UI，但 headless 测试通过 `AppState` 路径/命令入口绕过对话框；`egui_kittest` 无 GPU 测试覆盖启动布局、新建/打开/保存、dirty 确认与 Material 校验/编辑。
- [ ] `jobs` 后台任务/通道状态机建立并有 L1 测试（不 `sleep` 轮询、UI 线程轮询更新）；界面不 panic，错误显示为诊断；`cargo fmt --all -- --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test --workspace` 通过且不依赖 GPU/Gmsh。
