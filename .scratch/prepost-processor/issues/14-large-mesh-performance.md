# 大网格渲染、云图计算与交互性能策略

Type: grilling
Status: resolved
Blocked by: 06, 10

## Question

基于 [GUI 技术栈、3D 视口与应用架构定案](./06-gui-architecture.md)（`egui_wgpu` 自定义 wgpu 管线、CPU BVH `parry3d-f64` 拾取、拓扑与结果标量属性分离上传）、[后处理可视化映射与交互细化](./08-postprocessing.md)（节点级云图/变形/色标）与 [主界面布局与核心交互形态原型](./10-ui-prototype.md)，先查明 wgpu/egui_wgpu 缓冲上限、现有渲染/拾取/云图计算事实与基准，再定案首版大网格（十万级以上单元）性能策略：

- **目标规模与验收基准**：首版需要支持到什么规模（节点/单元/边界单元数）与交互要求（旋转/平移/缩放帧率、云图切换/变形缩放延迟、节点拾取响应时间）；如何用代表性算例/合成网格做基准与验收。
- **GPU 数据与缓冲策略**：索引类型（`u32` 索引）；顶点/索引/标量属性缓冲布局与体积；wgpu 默认 buffer limits 下何时需要拆分 draw/buffer 或多 draw call；结果字段切换与变形缩放时只更新标量/变形缓冲而不重建拓扑；显存/内存上限与超限时的降级/错误提示。
- **CPU 侧云图与拾取**：节点 von Mises/位移场计算与色标归一化何时计算、是否缓存；大网格 CPU BVH 构建成本、拾取数据结构与更新策略（几何不变时复用）；是否需要在结果切换时重算 BVH/属性。
- **大网格交互体验**：加载/求解/重建期间的进度与 UI 响应；首版是否设置软上限/警告（如超过 N 单元提示性能风险）；是否需要 LOD/裁剪/隐藏单元等优化，或明确留待后续。

产出：决策记录写入该 ticket 的 `## Answer`；被确认的领域术语更新到 `GLOSSARY.md`；必要的不可逆决策按 ADR 标准写入 `docs/adr/`。

## Answer

### 目标规模与验收基准
- 首版性能目标规模：**100,000 域单元**（2D Tri3/Quad4 与 3D Tet4 外表面渲染）。
- 验收环境：Apple M1 Pro 32 GB / macOS 27 arm64，用合成算例测量：
  - 旋转/平移/缩放：目标 **60 fps**，最低 **≥30 fps**；
  - 结果字段切换 / 变形缩放变更：**≤100 ms**；
  - 节点拾取响应：**≤50 ms**；
  - CPU BVH 构建：**≤500 ms**；
  - 网格加载/准备不阻塞 UI。
- 性能基准作为 local/release 显式运行项，不进入默认 `cargo test --workspace` 门禁（与 ticket 12 一致）；仅覆盖导入/渲染/云图/拾取交互，不包含 core 稀疏求解性能优化（留给后续 Phase）。

### GPU 数据与缓冲策略
- 使用 **`u32` 索引**；节点索引顶点缓冲（`[f32;3]` base positions）；渲染三角形为 3D 网格外边界三角面 / 2D 域单元三角化；线框（如保留）使用独立 line index buffer。
- 拓扑缓冲（positions + indices）仅在网格替换时重建；结果标量 `[f32]` per node 与位移 `[f32;3]` per node 分缓冲区：
  - 字段切换只上传标量缓冲 + 更新色标范围 uniform；
  - 变形尺度 / `Deformed` 切换只更新 uniform（自动缩放因子来自 `AnalysisReport.max_displacement_norm` / max |u|）；
  - 不重建拓扑、不逐帧上传。
- 单缓冲超过保守 **64 MiB** 时分块为多个 buffer + 多次 `draw_indexed`（不依赖 `MULTI_DRAW_INDIRECT`）；分配前检查所需尺寸与设备 limits。
- 事实基线：wgpu 30 默认 `max_buffer_size = 256 MiB`、`max_storage_buffer_binding_size = 128 MiB`；按节点索引布局估算 100k 节点 + 300k 三角形约 6.4 MB，1M 节点 + 3M 三角形约 64 MB，均低于默认上限。
- 软警告：**>500,000 域单元**或估算 GPU 数据 >128 MiB 时给出非阻塞 `Large mesh` 警告诊断，继续允许渲染；不设硬上限（设备/分配上限除外）；超过设备 limits 或分配失败时返回结构化错误诊断并**保留原场景**，不 panic、不静默丢数据。
- 首版不做 LOD、视锥裁剪、单元隐藏或 GPU ID-buffer 拾取（留待后续）。

### CPU 云图计算与拾取数据结构
- `AnalysisResult` 到达时上传/缓存位移缓冲（`u_full` → `f32` node-interleaved 3D 向量）；位移幅值/Ux/Uy/Uz/Nodal von Mises 按需计算一次并缓存 `[f32]` 标量数组 + min/max；`Nodal von Mises` 直接复用 solver 结果；切换字段只计算/上传该字段的标量数组；手动词色标范围只更新 uniform；缓存随新结果/网格替换失效；不在相机移动/重绘时重算。
- 拾取：CPU BVH（`parry3d-f64::TriMesh`）在网格替换时**一次性**构建，基于**参考（未变形）表面三角化**，在结果字段切换/变形缩放/deformed 开关时**不重建**；模型阶段的物理组/面选择使用该 BVH。
- Results 视图节点拾取按当前显示（含变形）节点位置做屏幕空间最近节点扫描（`O(N_surface)` per click，容差内命中），不重建 BVH、不使用 GPU ID-buffer；节点探针复用字段缓存值。单元拾取仍不纳入首版（ticket 13）。

### 大网格加载、后台准备与降级
- `.msh` 解析与视图准备（表面三角化、结果字段缓存、BVH 构建）在 `jobs` 后台线程执行；UI 显示不确定进度 + 阶段文本（如 `Loading mesh…`、`Building picking index…`），不伪造百分比；CPU 准备完成后再在渲染线程创建/上传 GPU 缓冲。
- 本地 mesh 导入/准备不新增取消语义（沿用 solver 无取消；Gmsh 任务取消不变）。
- 软警告、错误降级与恢复遵循 GPU 数据与缓冲策略一节；大网格操作不阻塞 UI、不逐帧分配内存；合成基准与验收记录在本地/发布前执行。
- 首版优化范围仅限上述缓冲/缓存/后台准备，不做网格简化、LOD、分块流式加载或异步着色器编译优化。

### 备注
- 本轮无新增领域术语，不新增 ADR；沿用 ticket 06/08/12/13 的既有架构与测试决策。
- 本 map 仅记录决策与需求；性能基准、缓冲分块与后台 mesh 准备由后续实现阶段落地。
