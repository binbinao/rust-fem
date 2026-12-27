# GUI 技术栈、3D 视口与应用架构定案

Type: grilling
Status: resolved
Blocked by: 02

## Question

基于 [Rust 桌面 GUI 与 3D 视口技术栈调研](./02-gui-stack-research.md) 的结论，定案桌面应用技术栈与模块架构：

- 选择 GUI 框架与 3D 视口/渲染方案（或者明确为何选某一候选），并确定与 `rust-fem` 工程的组织方式（同一 workspace crate、子 crate 拆分、前端入口等）。
- 划分模块与 seam：UI 状态/视图层、3D 视口渲染与拾取、Gmsh 适配器、求解服务/任务调度、文件 IO；明确哪些接口属于深模块。
- 桌面应用外壳能力：主窗口/菜单/文件对话框、项目打开/保存流程、后台求解线程与消息通道、错误呈现。
- 平台/打包假设：macOS 首版运行形态与跨平台可移植性的约束。

产出：决策记录写入该 ticket 的 `## Answer`；被确认的领域术语更新到 `GLOSSARY.md`；不可逆的架构/技术选型决策按 ADR 标准写入 `docs/adr/`。

## Answer

### GUI 框架与 3D 视口
- 定案：`eframe`/`egui 0.38.1` + `egui_wgpu 0.38.1` 自定义 wgpu 3D 视口（`wgpu 30.x` 跟随 egui）；文件对话框用 `rfd` 原生对话框；UI 测试基础用 `egui_kittest`。
- 首版使用窗口内 `egui::containers::menu::MenuBar`；原生 macOS 系统菜单栏不作为首版硬需求，后续按需通过 `muda` 接入。
- 不选 Tauri 2（JS/TS 双栈、旧 macOS 只能 WebGL2）、Slint（wgpu 3D 集成 unstable）、iced（发布滞后、wgpu ^27）、Qt + cxx-qt（双语言 + LGPL）。

### 工程组织
- 根 crate `rust-fem` 保持 core 库 + CLI，不引入任何 GUI/Gmsh 依赖。
- 根 `Cargo.toml` 增加 `[workspace]`，新增成员 `crates/rust-fem-gui`（binary crate，按 path 依赖根 crate）；全部 GUI 代码在该 crate 内；首版不再拆更多 crate。

### 平台与打包假设
- 首版 macOS arm64 以本地桌面二进制（`cargo run -p rust-fem-gui` / debug 或 release）为验收运行形态。
- 首版不要求 `.app` / `.dmg` 打包、代码签名/公证、universal binary 或 Gmsh 可执行文件捆绑（由后续独立 ticket 处理）。
- 跨平台可移植性通过跨平台依赖（eframe/egui、wgpu、rfd、`std::process`）保持，平台专有逻辑隔离在可选接缝中。

### 3D 视口渲染与拾取
- `egui_wgpu::CallbackTrait` 同一 RenderPass 内 `draw_indexed` 绘制；WGSL 负责网格表面、变形显示、von Mises 云图与颜色映射。
- 网格拓扑与结果标量属性分离上传；结果变化只更新标量/变形数据或 uniform，不重建拓扑缓冲。
- 拾取采用 CPU BVH 射线拾取（`parry3d-f64` `TriMesh`，与 core `f64` 坐标一致）：相机 + 鼠标位置构造世界空间射线，支持节点/边/面选择；拾取结果映射为 `Selection`（节点、单元、`PhysicalGroupRef`）并高亮；首版不使用 GPU ID-buffer（留作大网格性能备选）。
- 相机/投影矩阵复用 `nalgebra 0.35`（`f64`），实现轨道旋转/平移/缩放与自动适配网格包围盒；仅在 wgpu 上传边界转 `f32`。

### 模块划分与深模块 seam（`crates/rust-fem-gui`）
- `app`：`AppState` 持有 `ProjectState`（`CaseConfig` + `Mesh` + 可选 `AnalysisResult` + 路径/dirty）、UI 状态（选择/显示/对话框）与后台任务状态；对外提供打开/保存/导入/求解等命令方法。
- `ui`：纯 egui 视图（菜单、左树、属性面板、底部诊断/日志区、对话框），只调用 `app` 与 `viewport`，不直接调 Gmsh/求解器/文件 IO。
- `viewport`（**深模块**）：封装 wgpu 设备资源、管线、WGSL、GPU 缓冲、相机、拾取与高亮；对上层暴露窄接口（`set_scene(mesh, result, display)`、`ui(ui, state) -> ViewportEvent`、清除/聚焦选择），隐藏 wgpu/parry 细节。
- `gmsh`（**深模块**）：即 ticket 05 的 Gmsh Adapter，封装发现、临时目录、子进程、日志流、取消与错误分类；对外只暴露 `probe_gmsh` / `generate_mesh` / `convert_to_msh22` 及任务事件。
- `jobs`（**深模块**）：统一后台任务（`std::thread` + `mpsc` channel）与状态机（solver 无取消；Gmsh 任务可取消）；向 `app` 投递进度/结果/错误消息，不阻塞 UI。
- `project_io`：封装 `CaseConfig::from_file` / `save_to_file`、`read_gmsh_22` 与相对路径处理；4.x `.msh` 转换由 `app` 调度 `gmsh` Adapter 后交回解析，不直接调用 CLI。
- core `rust-fem` 保持 GUI-free/Gmsh-free；`app` 持有唯一可变状态；`ui`/`viewport`/`gmsh`/`jobs` 互不直接依赖。

### 桌面外壳、项目流程与错误呈现
- 单文档 `eframe` 原生窗口 + 窗口内 `MenuBar`；`rfd` 原生对话框打开/保存/导入；新建/打开/关闭时若 dirty 用确认对话框提示保存（ticket 04）。
- 求解与 Gmsh 操作走 `jobs` 后台线程；`AppState::update` 轮询任务 channel 并在任务活跃时 `request_repaint_after`，不跨线程调用 egui。
- 求解期间禁用模型输入编辑（ticket 04）；Gmsh 任务期间禁用冲突编辑，显示不确定进度 + 日志流，可取消。
- `ValidationIssue` / `FemError` / `GmshError` 统一转为结构化 `Diagnostic`（severity、来源阶段、消息、可选关联实体），显示在底部诊断/日志面板 + 状态摘要；阻塞性确认用模态对话框；不 panic。
- 菜单/面板具体条目与布局留给 [首版端到端工作流与交互功能清单](./07-workflow-scope.md) 与 [主界面布局与核心交互形态原型](./10-ui-prototype.md) 敲定。

### ADR
- [`docs/adr/0005-egui-wgpu-desktop-gui.md`](../../../docs/adr/0005-egui-wgpu-desktop-gui.md)
- [`docs/adr/0006-gui-workspace-and-modules.md`](../../../docs/adr/0006-gui-workspace-and-modules.md)
