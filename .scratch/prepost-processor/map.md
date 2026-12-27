# rust-fem 桌面前后处理器（集成 Gmsh）

## Destination

一份可交给 `/to-spec` 收束的架构与选型 spec：为 `rust-fem` 构建类似 Patran/Femap/PrePoMax 的本地离线桌面 GUI 前/后处理器，集成 Gmsh 作为几何/网格内核，覆盖首版单工况闭环（CAD 导入 + 自动网格生成 / `.msh` 导入 → 材料/边界条件/载荷编辑 → 调用 `rust-fem` 求解 → 静态变形与 von Mises 云图）。本 map 只产出决策与规划，不交付实现代码。

## Notes

- 领域术语查 `GLOSSARY.md`；沟通和文档使用简体中文（见 `AGENTS.md`）。tracker 约定见 `docs/agents/issue-tracker.md`，domain docs 规则见 `docs/agents/domain.md`。
- 首版能力限于 Phase 1 线性弹性（2D `PlaneStress`/`PlaneStrain` + 3D；Tri3/Quad4/Tet4/Hex8；Dirichlet/面载荷/节点力/体力）。求解内核采用同进程 Rust library API（纯 `solve`/`validate`），`case.json` + `.msh` 为首版唯一项目格式。
- 首版定位本地离线桌面应用；macOS arm64 优先开发验证，保留 Windows/Linux 可移植性；不做 Web/云端版。
- 首版后处理只做静态变形 + von Mises 应力云图 + 色标/数值查看。
- 按开源分发规划，项目许可证定为 MIT OR Apache-2.0（分发前补齐 LICENSE）；Gmsh 采用子进程 CLI + 文件交换隔离 GPL 义务且首版不随 `.app` 捆绑（见 [macOS 应用打包、签名公证与 Gmsh 捆绑策略](./issues/11-macos-packaging.md)）。
- 本 map 为 planning-only：每个非 research session 至多 resolve 一个 ticket；research tickets 可并行由 subagent 解决。tickets 用名称引用。

## Decisions so far

<!-- the index: one line per closed ticket, enough to judge relevance, then zoom the link for the detail the ticket holds -->

- [Gmsh 集成机制、许可与 macOS 环境调研](./issues/01-gmsh-research.md): 本机 Gmsh 5.0.0（含 OCC/FLTK）无官方 Rust API；GPL-2.0-or-later（闭源优先子进程）；默认写 4.2，写 2.2 需显式设置并留意 SaveAll/物理组重复；详见 `research/gmsh-integration` 分支。
- [Rust 桌面 GUI 与 3D 视口技术栈调研](./issues/02-gui-stack-research.md): 首选 `eframe`/`egui 0.38` + `egui_wgpu` 自定义 wgpu 3D 视口（纯 Rust、MIT/Apache、`egui_kittest` 可测；无原生 macOS 菜单）；次选 Tauri 2 + vtk.js/Three.js；详见 `research/gui-stack` 分支。
- [Nastran/CAE 前端工作流基线调研](./issues/03-cae-workflow-research.md): 共同骨架为左树 + 视口 + 右侧属性表单 + 底部消息/表格；首版建议 Model/Analysis/Results 三段式树、set 化 BC/载荷、物理组+节点拾取、`AnalysisReport` 校验展示与 `.vtu` 结果云图；详见 `research/cae-workflow` 分支。
- [前端数据模型、求解器接口与持久化格式](./issues/04-data-model-solver.md): 复用 core `Mesh`+`CaseConfig` 作为单一事实源；同进程纯 `solve`/`validate` API（`AnalysisResult` 含 `nodal_von_mises`）；`case.json`+`.msh` 唯一项目格式（flat 列表、单全局材料、不存 UI 状态、未知字段忽略、相对路径）；物理组 `(dim,tag,name)` 与 0-based 节点；Mesh 只读快照；后台线程无取消；ADR-0001/0002。
- [Gmsh 集成架构与 CAD/网格流水线](./issues/05-gmsh-architecture.md): 子进程 `gmsh` CLI + 文件交换（不链接/不嵌入 GUI，GPL 隔离）；首版 CAD STEP/STP、BREP、`.geo` → 2D Tri3 / 3D Tet4（IGES 经原型后移除），2.2 ASCII 输出采用 `SaveAll=0` + 显式 `domain` 物理组并自动转换 4.x 导入；两步探测生成边界物理组（`curve_<tag>`/`surface_<tag>`）；Gmsh Adapter 后台线程可取消、结构化错误；ADR-0003/0004。
- [GUI 技术栈、3D 视口与应用架构定案](./issues/06-gui-architecture.md): `eframe`/`egui 0.38` + `egui_wgpu` 自定义 wgpu 视口（CPU BVH 拾取、`nalgebra` 相机、窗口内 `MenuBar`）；独立 workspace crate `crates/rust-fem-gui`（`app`/`ui`/`viewport`/`gmsh`/`jobs`/`project_io`，core GUI-free/Gmsh-free）；首版本地桌面二进制，不要求打包；ADR-0005/0006。
- [首版端到端工作流与交互功能清单](./issues/07-workflow-scope.md): 单树 `Model`/`Analysis`/`Results` + 视口 + 右侧属性 + 底部诊断；`New Analysis Case` 即定 `case.json` 路径，`.msh` / CAD 生成落盘项目目录；2D/3D 由 `mesh.dim` 驱动；Material 草稿未定义与 BC/Load flat 表单；Check/Solve 流程与结果失效规则。
- [后处理可视化映射与交互细化](./issues/08-postprocessing.md): 结果字段（位移幅值/Ux/Uy/Uz(3D)/Nodal von Mises）、`x_def` 变形与 True/Auto/Custom 缩放、线性色标与自动/手动范围、SI 单位标注、`AnalysisReport`/反力探针、完整性守卫、节点级探针；验证以纯映射单测 + VTU/JSON 交叉校验 + `egui_kittest`。
- [Gmsh 集成最小可行性原型](./issues/09-gmsh-prototype.md): 子进程 + 2.2 管道 17/17 通过（Gmsh 5.0.0-git）；发现 `SaveAll=1` 破坏物理组并改为 `SaveAll=0`+`domain` 组；IGES surface-only 已移出首版；4.2 多组转换产生重复域单元可由校验捕获；原型见 `prototype/gmsh-pipeline` 分支。
- [主界面布局与核心交互形态原型](./issues/10-ui-prototype.md): 三变体 UI 原型（A Classic CAE / B Viewport-first / C Bottom-dock workbench）经用户选择 **A · Classic CAE**（左树 + 视口 + 右侧常驻 Inspector + 底部 Diagnostics，符合 ticket 07 四区基线）；28 项浏览器交互检查通过；原型见 `prototype/ui-layout` 分支。
- [macOS 应用打包、签名公证与 Gmsh 捆绑策略](./issues/11-macos-packaging.md): `cargo-packager` 生成 arm64 `.app`+`.dmg`（macOS 11+、product `rust-fem Pre/Post`、bundle ID 占位）；首版 ad-hoc、公开前 Developer ID+公证+staple 门禁；不捆绑 Gmsh（外部 CLI 前提）；GitHub Releases DMG+校验、无 MAS/自动更新/CI 门槛；许可证 MIT OR Apache-2.0（rust-fem contributors）；ADR-0007/0008/0009。
- [GUI 自动化测试与视觉验证策略](./issues/12-gui-testing-visual.md): L1 纯单元 + L2 无 GPU `egui_kittest` 为默认 `cargo test --workspace` 门禁；L3 wgpu 组件快照 opt-in/非硬门禁 + 人工 GUI checklist；Gmsh 用 fake CLI、真实 Gmsh/求解 E2E 显式/发布前；`.app` 冒烟在分发构建前；无新 ADR。
- [网格尺度约定与 Jacobian guard 的 UI 校验与提示](./issues/13-mesh-scale-jacobian-ui.md): 保持 SI/metre 假定且 `case.json` 不存单位；`MeshSizeMax` 仅有限 >0 + 显示 bbox/最大单元尺寸；`validate` 预检全部域单元 `det_j <= 1e-14`（不取 abs）、重复域单元与载荷引用边界退化，导入/生成不自动全量 validate；诊断含 0-based 域单元索引 + `Cell.id`/类型/节点/det_j/阈值；首版不做单元拾取/坏单元高亮；区分 Gmsh 阶段失败与本地校验失败。
- [大网格渲染、云图计算与交互性能策略](./issues/14-large-mesh-performance.md): 目标 100k 域单元（M1 Pro：60 fps 目标/≥30 fps，字段切换/缩放 ≤100 ms，拾取 ≤50 ms，BVH ≤500 ms）；`u32` 索引 + 节点索引顶点 + 独立标量/位移缓冲；字段切换只传标量，缩放只改 uniform；>64 MiB 分块 draw_indexed；>500k 单元/128 MiB 软警告；BVH 一次构建复用、Results 节点屏幕拾取 O(N_surface)；mesh 解析/准备后台化；无 LOD/GPU ID-buffer；无新 ADR。

## Not yet specified

_None._

## Out of scope

- 多工况管理、求解队列、脚本化/批处理、参数化设计
- 完整参数化 CAD 实体建模/特征树
- 动画、切片/等值面、矢量/张量、多工况对比、报告/图片导出等高级后处理
- Web/浏览器版、云端/协作服务
- Phase 2–4 非线性、损伤/相场、接触/壳实现（仅预留扩展点）
- 独立 GUI 项目文件格式（首版以扩展的 `case.json` + `.msh` 为主）
- 首版之外的跨平台（Windows/Linux）打包、分发与可移植性验证（后续跟进）
