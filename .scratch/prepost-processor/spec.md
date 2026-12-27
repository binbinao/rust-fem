# rust-fem Pre/Post Processor — 首版 Spec

Status: ready-for-agent

## Problem Statement

`rust-fem` 目前只有 Rust 库与 CLI 入口：用户必须手写 Gmsh `.geo` / `.msh` 文件、手工维护 Physical Group 名称、手写 `case.json`，再运行 CLI 求解并用外部工具（如 ParaView）查看 `.vtu` 结果。这个流程对 2D/3D 线性弹性分析不友好：

- 没有图形界面来浏览网格、拾取 Physical Group 或节点、直观编辑 Material / Boundary Conditions / Loads。
- 不能从 CAD 几何直接生成可求解的网格，也不能在导入新版 Gmsh `.msh` 时自动处理格式差异。
- 求解前缺少集中校验与可操作诊断（材料参数、边界引用、Jacobian、重复域单元等）。
- 求解后不能直接查看静态变形、**Nodal von Mises** 云图、色标与节点探针，结果与输入文件脱节。
- 独立使用 `gmsh` 与 `rust-fem` 之间没有受控的集成边界，桌面分发也没有打包/签名策略。

用户需要一个本地离线、macOS arm64 优先的桌面 **Pre/Post Processor**，覆盖首版单 **Analysis Case** 完整闭环：几何/网格准备 → Material / Boundary Conditions / Loads 编辑 → Check Model / Solve → 静态变形与 **Nodal von Mises** 结果查看，并能以 `case.json` + `.msh` 复现 CLI 求解。

## Solution

为 `rust-fem` 提供一个基于 `eframe`/`egui` + `egui_wgpu` 自定义 wgpu 3D 视口的桌面 **Pre/Post Processor**，保持 `rust-fem` core 为 GUI-free/Gmsh-free 的库与 CLI：

- 桌面应用以**单个 Analysis Case** 为文档单位，直接复用 core 的 **Mesh** 与 **CaseConfig** 领域模型，`case.json` + `.msh` 为唯一项目格式。
- 从 STEP/STP、BREP 或 `.geo`（经 **Gmsh Prerequisite** 子进程 CLI + 文件交换）生成 2D Tri3 / 3D Tet4 网格，或直接导入已有 `.msh`（2.2 ASCII 直接读取，4.x/二进制自动转换为 2.2）；物理组在视口中可选择与高亮。
- 在 **Classic CAE** 四区布局（顶部菜单/工具栏、左侧单树、中间 3D 视口、右侧常驻 Inspector、底部 Diagnostics / Log）中编辑单一全局 Material、flat 列表式 Boundary Conditions 与 Loads，并通过 CPU 节点拾取/探针查看结果。
- Check Model / Solve 在同一进程调用 core `validate` 与纯 `solve` API；所有静态/求解问题统一为结构化诊断，求解在后台线程执行，模型输入变更立即清除旧的 **Analysis Result**。
- 结果视图支持位移幅值/Ux/Uy/Uz（仅 3D）/Nodal von Mises 字段、变形显示与 True/Auto/Custom 缩放、线性色标与自动/手动范围、色标图例与 Max/Min 节点定位、**Analysis Report** 摘要与节点探针（位移、Nodal von Mises、反力分量）。
- 首版对 100,000 域单元规模设计（缓冲分离/缓存/后台准备，软警告降级）；macOS 打包采用 `cargo-packager` 的 arm64 `.app` + `.dmg`，首版 ad-hoc 构建、公开分发前执行签名/公证门禁；项目许可证定为 `MIT OR Apache-2.0`。

## User Stories

1. 作为一名 `rust-fem` 用户，我希望打开一个已有的 **Analysis Case**（`case.json`）并自动加载其相对 `mesh_path` 引用的 **Mesh**，以便继续编辑既有模型而不必重新输入。
2. 作为一名新用户，我希望执行 `New Analysis Case` 并立即选定 `case.json` 保存路径，以便在内存中建立草稿态文档而不会写出无效配置文件。
3. 作为一名用户，我希望在 **Mesh** 存在且 **Material** 有效后执行 `Save`（含快捷键）或 `Save As`，并把 `mesh_path`、`output_vtu`、`output_json` 写成相对项目目录的路径，以便项目目录可移动且与 CLI 互操作。
4. 作为一名用户，我希望在新建/打开/关闭时若有未保存修改（dirty）先得到模态确认，以便避免丢失输入。
5. 作为一名用户，我希望首版一次只处理一个 **Analysis Case**，不清除其他模式，以便避免多标签/多工况带来的歧义。
6. 作为一名用户，我希望导入 Gmsh 2.2 ASCII `.msh` 时直接解析并显示节点/单元/维度/物理组摘要，以便确认网格可用。
7. 作为一名用户，我希望导入 4.x 或二进制 `.msh` 时由应用经 **Gmsh Prerequisite** 自动转换为临时 2.2 ASCII 后解析，并把 2.2 `.msh` 保存到项目目录（同名冲突先询问覆盖），以便能消费 Gmsh 默认输出。
8. 作为一名用户，我希望从 STEP/STP、BREP 或 `.geo` 触发 `Generate Mesh`，可选全局最大单元尺寸（留空 = Gmsh auto，填写须有限且 > 0），应用自动按体积/面判定 3D/2D 并生成 2D Tri3 或 3D Tet4 网格，以便从 CAD 直接起步。
9. 作为一名用户，我希望 CAD 生成网格自动为每个边界实体创建 `curve_<tag>`（2D）或 `surface_<tag>`（3D）命名的 **Physical Group**，以便在 Boundary Conditions / Loads 中直接绑定。
10. 作为一名用户，我希望网格生成/转换在后台执行，看到不确定进度与流式 Gmsh 日志，并可取消（kill 子进程并清理临时文件），以便界面保持响应且失败/取消时不破坏现有网格。
11. 作为一名用户，我希望 Gmsh 缺失、版本过低、非零退出或转换失败时看到明确的安装/修复引导（如 `brew install gmsh` 或设置 `RUST_FEM_GMSH`），并保留当前项目与已有网格，以便安全重试。
12. 作为一名用户，我希望首版不随应用捆绑 Gmsh，而是从本机 `RUST_FEM_GMSH` → `PATH` → Homebrew 路径发现已安装的 CLI（>= 4.0），以便避免 GPL/AGPL 分发与动态库重定位问题。
13. 作为一名用户，我希望 **Mesh** 在 GUI 中只读且只能通过导入或重新生成整体替换；替换后旧节点/物理组引用不自动映射，而是由校验报告指出失效项，以便行为可预期。
14. 作为一名用户，我希望 Mesh 面板显示当前 bbox 对角线长度与最大单元尺寸读数，并在界面说明 SI/metre 假定，以便尽早发现单位/尺度异常。
15. 作为一名用户，我希望编辑单一全局 **Material**（`E`、`ν`、受 `mesh.dim` 约束的 `ElasticityKind`），新项目初始为未定义草稿态并阻止 Save/Check/Solve，以便不会带着缺失/非法材料求解。
16. 作为一名 2D 用户，我希望 Material 只允许 `PlaneStress`/`PlaneStrain`，所有向量/分量输入的 z 分量隐藏并强制为 0，以便界面与 2D 求解能力一致。
17. 作为一名 3D 用户，我希望 Material 只允许 `ThreeDimensional` 并显示 x/y/z 分量输入，以便编辑 3D 工况。
18. 作为一名用户，我希望编辑 flat 列表式 **Boundary Conditions**（`group` 或单个 0-based `node` 二选一、分量至少选一、单一 value），并通过树/视口拾取 **Physical Group** 或节点，以便快速施加 Dirichlet 约束。
19. 作为一名用户，我希望编辑 **Surface Traction**（仅边界维 Physical Group + 三分量）、**Nodal Force**（单个 0-based 节点 + 三分量）与 **Body Force**（单一全局向量），2D 下 z 分量禁用并强制为 0，以便完整定义 **Loads**。
20. 作为一名用户，我希望在视口中选中边界单元时高亮其所属 **Physical Group**，选中节点时显示 0-based 节点索引，以便视口与表单选择一致。
21. 作为一名用户，我希望 `Check Model` 收集并展示所有静态校验问题（材料、BC/载荷引用与维度、节点/分量越界、值有限性、约束冲突、重复域单元、域单元 `det_j <= 1e-14`、载荷引用边界退化），并在树节点/列表项标警告或错误，以便一次修正多个问题。
22. 作为一名用户，我希望 Jacobian/尺度诊断明确给出 `det_j`、阈值 `1e-14`、单元类型、0-based 域单元索引、`Cell.id`、0-based 节点列表、阶段与恢复建议（检查几何/单位/重新生成），同时 API 不取 `abs(det_j)`，以便定位反向/退化/缩放过小的单元。
23. 作为一名用户，我希望 `Solve` 总是先执行与 Check 相同的校验；存在 Error 时阻止求解并聚焦首条错误；通过后在后台求解并显示 `Solving…`/不确定进度，成功得到 **Analysis Result**，失败显示诊断并保留输入，以便流程可靠。
24. 作为一名用户，我希望任何模型输入变更（Mesh 替换、Material、Boundary Conditions、Loads）后立即清除旧 **Analysis Result** 并显示需重新求解/清除遮罩，求解失败也不保留旧结果或部分结果，以便不会看到过期结果。
25. 作为一名用户，我希望首版求解期间禁用会修改模型输入的编辑，但不提供求解中途取消（Gmsh 任务仍可取消），以便不破坏 core 同步求解 API。
26. 作为一名用户，我希望底部 Diagnostics / Log 展示统一结构化诊断（severity、来源阶段、消息、可选关联实体），能区分 Gmsh 阶段失败（含退出码/日志尾）与本地校验/求解失败，并能点击跳转到对应树节点，以便理解与恢复。
27. 作为一名用户，我希望选择结果字段（`Displacement Magnitude`、`Ux`、`Uy`、`Uz`（仅 3D）、`Nodal von Mises`）查看线性色标云图，并可在 `Deformed`（默认）/`Undeformed` 之间切换，以便直观检查结果。
28. 作为一名用户，我希望变形缩放支持 `True (1.0)`、`Auto`（按 `0.1 * bbox_diagonal / max_disp_norm`，零位移取 1.0）与 `Custom` 倍率，并显示当前有效倍率；切换字段不改变缩放模式，以便对比真实变形与夸张显示。
29. 作为一名用户，我希望结果字段默认自动计算 `[min, max]` 并支持手动词 min/max 与一键重置自动，以便观察特定区间。
30. 作为一名用户，我希望色标图例显示字段名、min/max、SI 单位（位移 m、Nodal von Mises Pa、反力 N，不做单位换算）及可点击的 Max/Min 节点（0-based），以便快速跳转到极值节点。
31. 作为一名用户，我希望查看 `AnalysisReport` 全部指标（节点/单元/自由度数量、相对残差、全局平衡误差、最大位移范数、反力和），以便确认收敛与全局平衡。
32. 作为一名用户，我希望在 Results 视图点击节点（容差内最近节点）查看节点探针：0-based 节点索引、坐标、位移分量与幅值、Nodal von Mises、反力分量（自由节点为 0）与当前字段值，以便定位数值；首版不提供单元拾取/坏单元 3D 高亮、矢量箭头、动画、切片/等值面等高级后处理。
33. 作为一名用户，我希望结果渲染前执行完整性守卫（`u_full`/`reaction_forces` 长度 = `n_nodes * dim`、`nodal_von_mises` 长度 = `n_nodes`、`report` 计数匹配、所有值有限），违例时报 Error 诊断并拒绝渲染、不 panic/不部分绘制，以便坏结果不会污染视图。
34. 作为一名用户，我希望 GUI 始终只消费内存 **Analysis Result**，不读取 `.vtu`/`output_json` 作为回退，也不因 `case.json` 的输出字段自动写文件；`.vtu`/`output_json` 仍由 CLI/测试辅助写出与交叉验证，以便职责清晰。
35. 作为一名用户，我希望主界面采用选定的 **Classic CAE** 四区布局：顶部窗口内菜单栏 + 工具栏、左侧单树（`Model` / `Analysis` / `Results` 常驻分区与 Physical Groups）、中间 3D 视口、右侧常驻 Inspector、底部 Diagnostics / Log，以便所有编辑与诊断始终可见。
36. 作为一名用户，我希望后台任务状态通过 UI 线程轮询更新（不跨线程调用 egui），任务活跃时持续重绘，且不 panic，以便界面稳定响应。
37. 作为一名使用约 100,000 域单元网格的用户，我希望在 Apple M1 Pro 32 GB 上旋转/平移/缩放达到 60 fps 目标（≥30 fps 下限）、字段切换/变形缩放 ≤100 ms、节点拾取 ≤50 ms、BVH 构建 ≤500 ms，以便大网格交互可用。
38. 作为一名大网格用户，我希望 `.msh` 解析与视图准备（表面三角化、字段缓存、BVH 构建）在后台线程执行，UI 显示阶段文本而不伪造百分比，超过 500,000 域单元或估算 GPU 数据 >128 MiB 时收到非阻塞 `Large mesh` 警告，设备 limits/分配失败时保留原场景并显示错误，以便性能风险透明且可恢复。
39. 作为一名用户，我希望物理组/面拾取使用网格替换时一次性建立的参考几何 CPU BVH，结果切换/缩放/deformed 开关不重建 BVH，Results 节点拾取按当前显示位置做屏幕空间最近节点扫描（无 GPU ID-buffer），以便结果交互稳定。
40. 作为一名 macOS 用户，我希望首版通过 `cargo-packager` 生成 arm64 的 `.app` + `.dmg`（最低部署目标 macOS 11.0；product name `rust-fem Pre/Post`，binary `rust-fem-gui`，bundle ID 占位 `com.rustfem.prepost`，初版 ad-hoc 签名、不公证），以便本地/小范围验证。
41. 作为一名发布维护者，我希望首次公开/外部分发前满足 **Public Release Gate**：补齐 `LICENSE-MIT`/`LICENSE-APACHE` 与 Cargo `license = "MIT OR Apache-2.0"`（版权行 `Copyright (c) 2026 rust-fem contributors` 占位）、Developer ID Application 逐项嵌套签名（`--options runtime --timestamp`，禁用 `--deep`）、`notarytool` 公证、`stapler staple` 与验证、Hardened Runtime 最小 entitlements，并通过 GitHub Releases 发布 `.dmg` + SHA-256；首版不做 Mac App Store、不内置自动更新、不把 CI/签名自动化作为当前门槛。
42. 作为一名用户，我希望 `rust-fem` core 继续 GUI-free/Gmsh-free、CLI 继续可运行且 `case.json` 读写保持向后兼容（新增字段可选 + `#[serde(default)]`，未知字段忽略），以便桌面端不污染现有求解器与脚本流程。
43. 作为一名维护者，我希望默认 `cargo test --workspace` 在无 GPU、无 Gmsh 的机器上通过（覆盖 L1 纯单元与 L2 无 GPU `egui_kittest` 交互测试），并由显式 opt-in 测试覆盖真实 Gmsh、wgpu 快照与发布前 `.app` 冒烟，以便反馈快速且可移植。
44. 作为一名维护者，我希望 `.app` 冒烟与人工 GUI 检查清单覆盖打开示例、基础编辑、Check/Solve、结果视图与 Gmsh 缺失提示，以便每次分发构建前验证真实用户路径。

## Implementation Decisions

### Workspace 与模块架构

- 根 crate `rust-fem` 保持 core 库 + CLI，不引入任何 GUI/Gmsh 依赖。
- 根 `Cargo.toml` 增加 workspace，新增 binary crate `rust-fem-gui`（按 path 依赖根 crate）；首版不再拆更多 crate。
- `rust-fem-gui` 内部模块划分与依赖方向：
  - `app`：`AppState` 持有 `ProjectState`（`CaseConfig` + `Mesh` + 可选 `AnalysisResult` + 路径/dirty）、UI 状态（选择/显示/对话框/面板）与后台任务状态；对外提供打开/保存/导入/生成/校验/求解等命令方法；唯一可变状态所有者。
  - `ui`：纯 egui 视图（菜单、左树、Inspector、诊断面板、对话框），只调用 `app` 与 `viewport`，不直接调用 Gmsh、求解器或文件 IO。
  - `viewport`（深模块）：封装 wgpu 设备资源、管线、WGSL、GPU 缓冲、相机/投影、拾取与高亮；窄接口暴露场景设置、视口 UI 交互事件、清除/聚焦选择等；隐藏 wgpu/parry 细节。
  - `gmsh`（深模块）：Gmsh Adapter，封装发现、临时目录、子进程、日志流、取消与结构化错误。
  - `jobs`（深模块）：统一后台任务（`std::thread` + `mpsc` channel）与状态机；solver 无取消，Gmsh 任务可取消，mesh 导入/准备后台执行无取消。
  - `project_io`：封装 `CaseConfig` 文件读写、`read_gmsh_22` 与相对路径处理；不直接调用 Gmsh CLI。
- 只有应用侧 Gmsh Adapter 调用 `gmsh` CLI；core 保持 Gmsh-free。`ui`/`viewport`/`gmsh`/`jobs` 互不直接依赖。
- 测试 seam：**唯一新增 seam** 是 `AppState` 命令接口；复用现有 core 公共 API seam 与 Gmsh CLI 进程边界（细节见 Testing Decisions）。

### 领域模型、引用与持久化

- 领域数据单一事实源为 core 的 `Mesh` + `CaseConfig`（补齐 `Serialize`/`PartialEq` 等能力）；GUI 交互状态（选中、相机、dirty、后台任务、显示模式）留在应用层，不建立平行 `ProjectModel`。
- `Mesh` 在 GUI 中是只读快照：不支持手工增删节点/单元或修改连接；只能通过导入或 Gmsh 重新生成整体替换；替换后旧节点/物理组引用不自动映射，由校验报告指出失效项。
- 引用语义：**Physical Group** 用 `(dimension, tag, name)` 定位（按 `(dimension, tag)` 唯一，序列化为 `case.json` 字符串时优先 `name`，无名写 tag 字符串）；节点统一采用 **Mesh** 的 0-based 稠密索引，不引入 Gmsh 原始 node tag。
- **Boundary Conditions** / **Loads** 与 `case.json` 的 flat 列表 1:1 映射（`dirichlet`、`surface_tractions`、`nodal_forces`、`body_force`）；不引入命名 BC/Load Set；UI 树按类别展示，列表项使用不持久化的自动显示标签。
- 首版单一全局 **Material**；`mesh.dim` 是唯一维度来源并决定合法 `ElasticityKind`（2D 仅 `PlaneStress`/`PlaneStrain`，默认 `PlaneStress`；3D 仅 `ThreeDimensional`）；2D 下所有向量/分量输入隐藏/禁用 z 分量并强制 `z=0`。
- `case.json` + 引用的 `.msh` 是首版唯一项目格式：
  - `CaseConfig` 及其 spec 类型补齐 `Serialize`，保证 round-trip；新增字段一律可选 + `#[serde(default)]`，未知字段继续忽略（不启用 `deny_unknown_fields`）。
  - 加载沿用相对 `case.json` 目录的路径解析；保存时 `mesh_path`/`output_vtu`/`output_json` 写相对项目目录路径，对称保存 helper 处理路径 rebase。
  - 不把 UI 状态写入 `case.json`；`case.json` 不含任何尺度/单位元数据。
  - 首版不做独立 GUI 项目文件格式。
- 一致 SI/metre 假定：模型坐标与结果显示均按输入单位解释（位移 m、von Mises Pa、反力 N；小字说明“按输入一致 SI 单位假定”），不做单位换算/单位选择；`MeshSizeMax` 留空为 auto，填写仅要求有限且 > 0，不做任意绝对阈值拦截；Mesh 面板显示 bbox 对角线与最大单元尺寸读数。

### core 求解器 API、校验与诊断契约

- 纯求解入口：`LinearStaticAnalysis::solve(&Mesh, &CaseConfig) -> FemResult<AnalysisResult>`，不读写文件；`AnalysisResult` 包含 `report: AnalysisReport`、`u_full`（node-interleaved）、`reaction_forces`、`nodal_von_mises`（节点 Nodal von Mises 始终计算并返回，复用现有体积加权平均算法）。
- VTU/JSON 写出拆成独立 helper（CLI 或显式导出调用）；`write_vtu` 消费 `AnalysisResult::nodal_von_mises`，不重复计算；保留现有 `LinearStaticAnalysis::run` 作为 CLI/向后兼容便利封装（内部调用 `solve` + 按配置写输出）。
- 集中校验入口：`validate(mesh, case) -> Vec<ValidationIssue>`（空 vec 表示合法），收集所有可静态检测的问题，不 fail-fast；`ValidationIssue` 含稳定 `code`、`message`、`target`（字段/节点/单元/物理组/BC/Load 等实体）与可选 `severity`（首版只产 Error，预留 Warning）。
- 校验归属与规则（首版）：
  - 结构性规则：Material 参数与 `mesh.dim` 兼容、Poisson 范围、2D z=0、物理组解析与维度、节点/分量越界、值有限、约束冲突、无域单元等。
  - 域单元 Jacobian 预检：遍历全部域单元在所有 Gauss 点的 `det_j`，沿用 `!is_finite() || det_j <= 1e-14` 阈值、绝不取 `abs(det_j)`，收集所有失败单元。
  - 重复域单元（相同 `cell_type` + 相同节点集）为校验错误，不静默重复组装；同一边界单元属于多个物理组允许（MSH2 所需）。
  - 对 `surface_tractions` 引用的边界 **Cell** 检查退化（零长度 `Line2` / 零面积 `Tri3`/`Quad4`）。
  - 直接调用求解器时 element kernel 内现有 Jacobian guard 保留为防御；GUI 正常流程在 Check/Solve 前被 `validate` 阻止。
- 保留 `FemError::NegativeJacobian { element_id, det_j }` 现有语义：`element_id` 为 `Cell.id`（Gmsh element tag 或 1-based 顺序 id），不是 0-based 稠密索引；已有错误 Display 语义与测试不破坏。边界退化等求解期 `FemError::Mesh(String)` 作为兜底诊断显示可读消息，不依赖解析错误字符串获取结构化字段。
- 网格导入/生成后不自动执行完整 `validate`：仅解析与结构检查；UI 记录 info 日志（“Mesh loaded: N nodes / M elements — run Check Model”）；Check Model 与 Solve 才执行完整校验。不自动修复/自动缩放网格。
- 求解错误（Cholesky 奇异/`MissingConstraint`、相对残差/全局平衡失败、求解期 Jacobian 等）统一映射为带上下文的 `Diagnostic`。

### Gmsh Integration 与网格流水线

- 采用受控子进程调用 `gmsh` CLI + 文件交换：`fork/exec` headless `gmsh`，输入 CAD/`.geo`/`.msh`，输出 2.2 ASCII `.msh`，读取 stdout/stderr 日志；不链接 `libgmsh`、不维护 Rust FFI、不嵌入/启动 Gmsh FLTK GUI、不使用 `drawInCurrentContext`。
- **Gmsh Prerequisite**：首版不捆绑 Gmsh；发现顺序 `RUST_FEM_GMSH` 环境变量 → `PATH` 中 `gmsh` → macOS `/opt/homebrew/bin/gmsh`、`/usr/local/bin/gmsh`；探测 `gmsh --version` 要求 >= 4.0（本机 5.0.0-git 为验证基线）；缺失/不可执行/版本过低返回明确诊断与安装引导（`brew install gmsh` 或 gmsh.info 安装并设置 `RUST_FEM_GMSH`）。
- 首版几何输入：STEP/STP、BREP（Gmsh OCC 导入）与 Gmsh 原生 `.geo`；**IGES/IGS 已因原型发现 surface-only 而移除**。`.msh` 导入由独立路径处理。
- 2D/3D 自动判定：含体积实体 → 3D，仅含面实体 → 2D；首版只生成一阶单元：2D Tri3、3D Tet4；不做二阶与 recombine（Quad4/Hex8 仅通过导入已有 `.msh` 支持）；用户网格参数只暴露全局最大单元尺寸（`Mesh.MeshSizeMax`/`-clmax`，默认 auto）。
- 两阶段 CAD 生成流程（原型验证）：`gmsh -0` 探测 `.geo` 输出维度/实体 tags（`Printf` 协议）→ 生成含字面量物理组名的 `.geo` 脚本 → `gmsh -2`/`-3` 生成网格。原因是 Gmsh 不在单个 `.geo` 循环中接受动态字符串作为 `Physical` 名称参数。
- 生成网格必须写 MSH 2.2 ASCII：`Mesh.MshFileVersion=2.2`、`Mesh.Binary=0`、**`Mesh.SaveAll=0`**，并显式创建域物理组（3D `Physical Volume("domain")` / 2D `Physical Surface("domain")`）；`Mesh.SaveAll=1` 在 Gmsh 5.0.0 下会把所有元素 physical tag 写成 `0`，导致 `boundary_cells` 绑定失效（原型发现并已修正决策）。
- 物理组创建/命名：CAD 生成时自动为每个边界实体（维度 `mesh.dim-1`）创建命名物理组——2D `curve_<entity_tag>`、3D `surface_<entity_tag>`；域单元不需要用于 BC/载荷绑定的物理组但生成时仍需 `"domain"` 域组（见上）；不为点/更低维实体自动建组。每个实体至多属于一个物理组。
- `.msh` 导入：2.2 ASCII 直接解析；4.x/二进制自动经 `gmsh <in> -format msh22 -o <out> -save` 转为临时 2.2 ASCII 后解析（转换保留原物理组）；仅支持一阶单元 Tri3/Quad4/Tet4/Hex8 + 边界 Point/Line2，高阶或 wedge/pyramid 等报明确错误；`.geo` 输入直接 `gmsh -2 -format msh22` 透传，物理组由脚本自身声明。
- Gmsh Adapter API：`probe_gmsh`、`generate_mesh(input_geometry, max_element_size, output_path)`、`convert_to_msh22(input_path, output_path)` 及任务事件；跨边界只传文件路径/参数与 stdout/stderr 文本。
- 后台执行与取消：网格生成/转换走后台线程，显示不确定进度 + 流式日志；Gmsh 任务支持 kill 子进程取消并清理临时文件返回 `Cancelled`；临时文件放系统临时目录，输出 `.msh` 先写临时位置，解析/结构检查成功后再替换项目目标文件；失败/取消保持项目与已有网格不变。
- 结构化错误：`GmshNotFound`/`GmshUnsupportedVersion`、`GmshSpawnFailed`、`GmshNonZeroExit { stage, exit_code, log_tail }`、`MeshParse(FemError)`、`Cancelled`、临时 I/O 错误；GUI 展示阶段、退出码与 stderr 摘要，不 panic。
- `.msh` 导入与 Gmsh 转换成功后：把 2.2 `.msh` 复制/保存到项目目录（目标存在询问覆盖），`mesh_path` 设为相对路径；失败保持原网格。`.msh` 解析与视图准备（大网格）走后台 `jobs`，无取消。

### 应用工作流、UI 布局与交互

- 主界面采用选定的 **Classic CAE** 四区固定布局：
  - 顶部窗口内 `MenuBar`（窗口内菜单栏；原生 macOS 系统菜单栏留待后续） + 工具栏（`Import Mesh`、`Generate Mesh`、`Check Model`、`Solve` 等）。
  - 左侧单棵树，常驻顶级分区 `Model`（Mesh/物理组列表、Material、Boundary Conditions、Loads）、`Analysis`（Case 状态、Check/Solve、校验摘要）、`Results`（结果状态与入口）。
  - 中间 3D 视口 + 视口左下角 color legend overlay；右侧常驻 Inspector 显示上下文属性/编辑表单与结果控制；底部可折叠 Diagnostics / Log 面板。
  - 单文档 `eframe` 原生窗口；`rfd` 原生文件对话框用于打开/保存项目、导入 `.msh`、选择 CAD/`.geo` 与输入; 阻塞性确认使用模态对话框；不 panic。
- 项目流程命令使用 **Analysis Case** 术语：`New Analysis Case`（立即选定 `case.json` 保存路径并进入草稿态，不写无效文件）、`Open Analysis Case`（加载配置与相对 `mesh_path`；失败保持当前项目不变；4.x/二进制经转换后解析，不覆盖原文件）、`Save`（快捷键；在 mesh 存在且 Material 有效后写出相对路径，否则禁用并提示缺失项）、`Save As`（路径 rebase）。
- 编辑与选择：
  - Material：新项目导入/生成网格后初始未定义（`Option<MaterialSpec>` 草稿态，树警告，E/ν 为空，kind 按 `mesh.dim` 预选）；字段旁即时校验（E 有限且 >0；ν 满足对应 kind 范围）；Material 未定义/无效阻止 Save/Check/Solve；打开已有 `case.json` 时可编辑已有材料。
  - Boundary Conditions：flat 列表，`group`/`node` 二选一，`group` 下拉列出 `dimension < mesh.dim` 物理组（边框维优先，展示 dim/tag/name），`node` 支持 0-based 输入或视口拾取；分量复选框（2D x/y，3D x/y/z）至少一选；`value` 单值默认 0；可增/改/删。
  - Surface Traction：仅 `dimension == mesh.dim - 1` 的边界物理组，三分量（2D z 强制 0）；组可从下拉或视口拾取边界单元映射 `PhysicalGroupRef` 并高亮同组；可增/改/删。
  - Nodal Force：单个 0-based 节点 + 三分量（2D z=0）；Body Force：单一全局向量默认 `[0,0,0]`（2D z=0）。
  - 视口拾取：单击边界单元选中其物理组并高亮同组边界单元（隐藏面以虚线轮廓显示）；单击节点选中并显示 0-based 索引；拾取结果可直接填入当前编辑表单；不做多选批量操作、坐标系选择（恒全局坐标）、符号颜色自定义；物理组只读（不改名/新建）。
  - 2D/3D 统一工作流：不设独立 2D/3D 模式页面；无网格时维度控件禁用并提示先导入/生成网格；更换网格维度后不自动改写已填数值，由校验报告提示 Material kind 与 z 分量需修正；2D 视口默认顶视/适配 XY，交互与 3D 一致。
- Check / Solve / 结果失效：
  - `Check Model` 执行完整校验，问题进底部诊断面板并在树节点/列表项标记；点击诊断项跳转对应树节点/实体；只校验不求解。
  - `Solve` 先自动执行相同校验；存在 Error 阻止求解并聚焦首条错误；通过后启动后台求解，禁用模型输入编辑、显示不确定进度；成功保存 `AnalysisResult` 并使 `Results` 可用，失败显示结构化诊断并保留输入。
  - 任何模型输入变更成功后立即清除旧 `AnalysisResult`，`Results` 显示“尚未求解/需重新求解”遮罩；结果不持久化到 `case.json`，重开项目后 Results 为空需重新求解；求解期间禁用修改模型输入；首版无求解中途取消。
  - GUI 求解只在内存产生 `AnalysisResult`，不因 `case.json` 的 `output_vtu`/`output_json` 自动写文件；首版不做 GUI 的 VTU/JSON/报告/图片导出。
- 统一诊断模型：`ValidationIssue` / `FemError` / `GmshError` 统一转为结构化 `Diagnostic`（severity、来源阶段、消息、可选关联实体）；展示在底部诊断/日志面板 + 状态摘要；结构化诊断包含稳定 `code`（如 `MESH_NEGATIVE_JACOBIAN`、`MESH_DEGENERATE_BOUNDARY`、`MESH_DUPLICATE_DOMAIN`）、severity、阶段（import/validate/solve）、`CellType`、0-based 稠密域单元索引 + `Cell.id`、0-based 节点索引列表、`det_j`/阈值或边界长度/面积、可操作恢复提示；`Cell.id` 单独称为 “cell id / Gmsh element tag”；节点/域单元索引统一 0-based 并标注。首版不做通用单元拾取/坏单元 3D 高亮，点击诊断不自动高亮单元。
- 后台任务与线程：求解与 Gmsh 任务、大网格导入/准备走 `jobs`；`AppState::update` 轮询任务 channel 并在任务活跃时 `request_repaint_after`，不跨线程调用 egui；大网格准备阶段文本（`Loading mesh…`、`Building picking index…`），不伪造百分比。

### 后处理可视化映射与视口渲染/性能

- 结果字段（Results 视图）：`Displacement Magnitude`、`Ux`、`Uy`、`Uz`（仅 3D）、`Nodal von Mises`（直接使用 `AnalysisResult::nodal_von_mises`，不重算/不做单元值或额外平均）；2D 字段列表不含 `Uz`；不提供其他应力/应变分量、矢量箭头、张量、动画、切片等。
- 变形显示：`x_def = x + scale * u`，`u` 来自 node-interleaved `u_full`（2D x/y，3D x/y/z）；`Undeformed`/`Deformed` 切换（默认 `Deformed`），不做未变形线框叠加；缩放模式 `True (1.0)`、`Auto`、`Custom`（用户倍率）；`Auto` 规则 `scale = 0.1 * bbox_diagonal / max_disp_norm`（零位移取 `1.0`）；当前有效倍率显示在 Results 面板；切换字段不改变缩放模式。
- 色标与图例：当前字段节点值线性连续色带（蓝→青→黄→红）；默认自动范围 `[min,max]`；支持手动 min/max + 重置自动；图例显示字段名、min/max 数值、色带，并列出全局 `Max/Min` 及对应 0-based 节点索引（可点击定位）；不做对数刻度、离散分段、多色图切换；数值自适应有效位数/科学计数法，不提供单独数字格式设置。
- 单位与报告：SI/metre 约定（位移 m、von Mises Pa、反力 N），不换算；`AnalysisReport` 全字段在 Results 摘要表格与 Analysis 状态区展示，不写入 `case.json`；`reaction_forces` 不渲染矢量，节点探针显示选中节点反力分量（约束节点非零、自由节点为 0）。
- 缺失/过期/不完整结果：无结果显示“尚未求解/需重新求解”、视口只显示模型、Results 控件禁用；不读取 `.vtu`/`output_json` 回退；求解失败全有或全无；渲染前完整性守卫：`u_full.len()==n_nodes*dim`、`nodal_von_mises.len()==n_nodes`、`reaction_forces.len()==n_nodes*dim`、`report.n_nodes==mesh.nodes.len()`、`report.n_elements==mesh.domain_cells().len()`、所有值有限；违例显示 Error 诊断并拒绝渲染、不 panic、不部分绘制。
- 2D/3D 显示差异：2D 变形仅在 XY 内（保留原 z）、默认顶视/适配 XY、`reaction_forces` 长度 `n_nodes*2`、探针仅 x/y；`PlaneStress`/`PlaneStrain` GUI 映射一致（`PlaneStrain` 的 `szz` 已由 solver 计入 `nodal_von_mises`）；3D 含 `Uz`、x/y/z 探针与三维变形。
- 节点拾取/探针：Results 视图只做节点级数值查看；点击节点附近（屏幕容差内）或点击图例 Max/Min 定位节点；选中节点高亮并显示 0-based 节点索引、原始坐标、位移分量与幅值、Nodal von Mises、反力分量与当前字段值；点击空白清除选择；不提供框选/多节点表格/单元探针。
- 渲染架构（ticket 06/14）：
  - `egui_wgpu::CallbackTrait` 在同一 RenderPass 内 `draw_indexed` 绘制；WGSL 负责网格表面、变形显示、云图与颜色映射（线性色带 + 范围 uniform）。
  - GPU 数据：`u32` 索引；节点索引顶点缓冲 `[f32;3]` base positions；渲染三角形为 3D 外边界三角面或 2D 域单元三角化；线框如保留使用独立 line index buffer；结果标量 `[f32]` per node 与位移 `[f32;3]` per node 分缓冲区。
  - 拓扑缓冲仅在 Mesh 替换时重建；字段切换只上传标量缓冲 + 更新色标范围 uniform；变形尺度 / Deformed 切换只更新 uniform（自动缩放来自 `AnalysisReport.max_displacement_norm`/max |u|）；不逐帧上传/分配。
  - 单缓冲超过保守 64 MiB 时分块为多 buffer + 多次 `draw_indexed`（不依赖 `MULTI_DRAW_INDIRECT`）；分配前检查所需尺寸与设备 limits；超设备 limits 或分配失败 -> 结构化错误诊断并保留原场景，不 panic、不静默丢数据。
  - wgpu 30 默认 limits 基线：`max_buffer_size=256 MiB`、`max_storage_buffer_binding_size=128 MiB`、`max_vertex_buffers=8`、`max_vertex_attributes=16`、`max_bind_groups=4`。
  - CPU 云图缓存：`AnalysisResult` 到达时上传/缓存位移缓冲；字段按需计算一次并缓存 `[f32]` 标量数组 + min/max；`Nodal von Mises` 直接复用 solver；手动词范围只改 uniform；缓存随新结果/网格失效；相机/重绘不重算。
  - 拾取：CPU BVH（`parry3d-f64::TriMesh`）在 Mesh 替换时按参考（未变形）表面三角化一次性构建；模型阶段物理组/面选择使用该 BVH；结果字段切换/变形缩放/deformed 开关不重建；Results 节点拾取按当前显示（含变形）节点位置做屏幕空间最近节点扫描（`O(N_surface)` per click，容差内命中），无 GPU ID-buffer。
  - 性能目标与软警告：目标 100,000 域单元，Apple M1 Pro 32 GB/macOS 27 arm64 上旋转/平移/缩放 60 fps 目标/≥30 fps 下限、字段切换/缩放 ≤100 ms、节点拾取 ≤50 ms、CPU BVH 构建 ≤500 ms；>500,000 域单元或估算 GPU 数据 >128 MiB 给非阻塞 `Large mesh` 警告，无硬上限（设备/分配例外）；首版不做 LOD/视锥裁剪/单元隐藏/网格简化/分块流式加载/异步着色器编译。
  - 大网格准备：`.msh` 解析与视图准备（表面三角化、字段缓存、BVH）在 `jobs` 后台线程，UI 显示不确定进度 + 阶段文本；CPU 完成后渲染线程创建/上传 GPU 缓冲；本地 mesh 准备无取消；Gmsh 任务取消与 solver 无取消不变。

### 打包、分发与许可证

- 采用 `cargo-packager` 作为唯一打包入口（配置入库，不手写自定义 Info.plist/打包脚本），生成 macOS arm64 `.app` + `.dmg`；不出 universal/Intel。
- 元数据暂定：product name `rust-fem Pre/Post`，binary `rust-fem-gui`，bundle ID `com.rustfem.prepost`（占位，正式签名前可改），图标先用占位/生成图标（最终资产实现阶段补齐）；最低部署目标 macOS 11.0（验证基线 macOS 27 arm64，未测旧系统；发布前按依赖实际支持确认或上调）。
- 分阶段签名：
  - 首版 v0.1 为 **Ad-hoc Build**：ad-hoc 签名 `.app` + `.dmg`，不公证、不需要 Apple Developer 账号；发布说明注明 quarantine 处理（右键 Open 或 `xattr -dr com.apple.quarantine`）。
  - 首次公开/外部分发前执行 **Public Release Gate**：只用 Developer ID Application 证书；证书/私钥与 notarization 凭据（App Store Connect API Key 或 Apple ID 应用专用密码）只存钥匙串/CI secrets、不提交仓库；嵌套项逐个 `codesign --options runtime --timestamp` 后签 `.app` 主体（禁用 `--deep`）；`xcrun notarytool submit ... --wait` → `xcrun stapler staple` → `codesign --verify --deep --strict --verbose=2` + `spctl -a -vv`；启用 Hardened Runtime，初始不申请 JIT/disable-library-validation 等放宽 entitlements，遇 wgpu/依赖加载问题才最小化添加并记录。
- 分发/更新：公开后经 GitHub Releases 上传 `.dmg` + SHA-256；不做 Mac App Store 版本；首版不内置自动更新（后续再评估 Sparkle 或打包器 updater）；版本从 SemVer `0.1.0` 起，与根/workspace Cargo 版本对齐；当前无 git remote 先产出本地 `.app`/`.dmg`，公开前接通 Releases；不把 CI/签名自动化作为当前门槛，公开签名发布时再配置 macOS runner + secrets 自动化；`.app` 冒烟与发布检查清单写入 docs，与发布门禁合并。
- 许可证：`MIT OR Apache-2.0`；首次分发前必做：根目录 `LICENSE-MIT` 与 `LICENSE-APACHE`，根 crate 与 workspace 成员 Cargo.toml 统一 `license = "MIT OR Apache-2.0"`；版权行暂用 `Copyright (c) 2026 rust-fem contributors`（公开前可替换）。
- Gmsh 不随 `.app` 捆绑；继续按 **Gmsh Prerequisite** 发现外部 CLI。

## Testing Decisions

### Seams（已确认）

- **唯一新增 seam**：`rust-fem-gui` 的 `AppState` 命令接口。UI 与 headless `egui_kittest` 测试共用；所有交互测试通过它驱动并观察外部状态/可访问性/诊断（不依赖真实对话框、GPU 或真实后台线程；路径、job runner、Gmsh 调用可注入）。
- **复用现有 core 公共 API seam**：`validate`、`LinearStaticAnalysis::solve`/`AnalysisResult`、`CaseConfig` 序列化、Gmsh 2.2 parser；CLI 与 GUI 共用，覆盖校验/Jacobian/重复域/求解/结果数值。
- **复用现有 Gmsh CLI 进程边界**：fake executable 脚本测试发现/版本/错误分类/取消；真实 Gmsh E2E 按显式环境/feature/`#[ignore]` 运行（不算新代码抽象 seam）。
- viewport 纯映射/拾取数学直接单元测试；不把 wgpu 渲染抽象成额外 seam；GPU 视觉与 `.app` 走 opt-in snapshot/人工 checklist/发布冒烟。

### 好测试的定义

- 只测试通过 seam 可观察的外部行为（命令结果、状态转换、诊断/UI 文本/可访问性、文件 round-trip、数值映射/边界错误），不绑定内部私有结构或像素级细节。
- 所有值断言使用显式容差（`approx` 等），浮点不使用相等断言。
- 测试确定、隔离、不联网、不依赖本机 Gmsh/GPU 才能通过默认套件；临时文件使用独立临时目录并清理。

### 分层与覆盖

- **L1 纯单元/组件测试（默认 `cargo test --workspace`）**：
  - core：验证规则、Jacobian（不取 abs）、重复域单元、材料/BC/载荷校验、`CaseConfig` round-trip、`read_gmsh_22` 2.2 fixtures、`AnalysisResult` 映射；沿用现有 `tests/`（patch/rigid_body/MMS/analytical/cli_smoke）与 VTU/JSON 交叉校验作为 prior art。
  - GUI 非窗口模块：viewport 投影/拾取数学与 `x_def = x + scale*u` 映射、结果字段提取/自动缩放/min-max/完整性守卫、`project_io` 路径与 `save_to_file` rebase、`jobs` 状态机与真实线程/取消（barrier/`recv` 超时，不依赖 sleep）、`gmsh` 错误分类/fake CLI 脚本（Unix 失败路径 `cfg(unix)`）。
  - 结果映射与现有输出交叉验证：对现有基准/夹具运行 `solve`，解析 `write_vtu`/JSON helper 产物，断言 `AnalysisResult` 的 `u_full`/`nodal_von_mises` 与 VTU `Displacement`/`NodalVonMises`、JSON `u_full` 数值一致；派生字段（位移幅值、自动缩放因子等）用手算/解析解校验。
- **L2 无 GPU `egui_kittest`（默认 `cargo test --workspace`）**：
  - 使用 `Harness::new_ui_state` 测试 Classic CAE 布局下的树选择、Material/BC/Load 表单编辑、编辑后 stale 流程、Check/Solve 状态机（注入确定性 job runner）、诊断列表、dirty/确认对话框、快捷键与菜单。
  - 不驱动真实 `rfd` 文件对话框与真实 wgpu 渲染；路径通过不弹框的命令/路径入口传入；后台任务通过注入 job runner 或手动泵 channel 推进，不在 UI 测试中 `sleep` 轮询；真实线程/取消由 `jobs` L1 覆盖。
  - 样例数据复用 `examples/cantilever_q4` 与 `tests/fixtures`（只读复制到临时目录），不重复提交大 mesh；临时目录/DTO 路径管理集中在测试 helper。
- **L3 wgpu 视觉/真实窗口（opt-in，非默认硬门禁）**：
  - 首版不把 wgpu 截图对比作为默认/硬门禁；本地验证 `egui_kittest` 的 `wgpu`+`snapshot` 可用后，仅保留少量稳定、组件级快照（如 3D 视口着色/色标图例；固定逻辑尺寸、固定测试字体、固定数据、macOS arm64 GPU 环境），放在 cargo feature 或 `#[ignore]` 后按需运行；不截图易受系统字体/原生对话框影响的整窗。
  - 快照基准放 GUI 测试的快照目录，提供显式更新方式（`UPDATE_SNAPSHOTS=1`），变更说明要求审查截图差异。
  - 视觉回归以发布前人工检查清单为主：增补 `docs/user-testing-guide.md` GUI 章节，覆盖 Classic CAE 四区布局、树/Inspector/诊断/Modal 状态、云图/图例/变形/探针、无 Gmsh 时的安装引导。
- **L4 打包 `.app` 与真实端到端（显式/分发前）**：
  - 真实 `gmsh` 端到端生成/转换测试用 `#[ignore]` 或环境变量/feature 显式开启（默认不跑；macOS 本地/发布前必跑）；解析器测试用 checked-in 2.2 `.msh` fixtures。
  - 真实求解快速 smoke：用显式/发布前测试通过真实 `LinearStaticAnalysis::solve`（小夹具）打通“打开/导入 → 求解 → `AnalysisResult` → 视图状态”端到端链路，不重复数值收敛验证。
  - 每次内部/公开分发构建前对打包后的 `.app` 做冒烟（启动、打开示例、基础编辑、Check/Solve、结果视图、Gmsh 缺失提示），与发布检查清单合并。

### 门禁与命令

- 本地/未来 CI 必跑：`cargo fmt --all -- --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test --workspace`（默认包含 core 与 GUI 的 L1/L2；不要求 GPU 或 Gmsh；默认 `cargo test` 不得因本机无 Gmsh/无 GPU 而失败）。
- 涉及 core 载荷/组装/本构/单元改动时仍执行既有 Python cross-oracle（`uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py`）；纯 GUI 改动不额外强制 oracle。
- L3 视觉快照、真实 Gmsh 端到端、性能基准通过 feature/`#[ignore]`/环境变量按需运行；当前无 CI/remote，由本地在 GUI 改动与发布前执行。
- 性能基准（100k 域单元目标、M1 Pro 时序目标，ticket 14）local/release 显式执行，不进入默认无 GPU 测试。

## Out of Scope

- 多工况管理、求解队列、脚本化/批处理、参数化设计。
- 完整参数化 CAD 实体建模/特征树。
- 动画、切片/等值面、矢量/张量、多工况对比、报告/图片导出等高级后处理。
- Web/浏览器版、云端/协作服务。
- Phase 2–4 非线性、损伤/相场、接触/壳实现（仅预留扩展点）；core 稀疏求解性能优化。
- 独立 GUI 项目文件格式（首版以 `case.json` + `.msh` 为主）；UI 状态持久化到 `case.json`。
- 命名 BC/Load Set、按区域多材料、材料库/预设、单位换算/单位选择、表达式输入、坐标系选择、符号颜色自定义。
- GUI 的 VTU/JSON/报告/图片导出；从 `.vtu`/`output_json` 读取结果回退。
- 通用单元拾取、坏单元 3D 高亮/定位、框选/多节点表格/单元探针；LOD、视锥裁剪、单元隐藏、网格简化、分块流式加载、GPU ID-buffer 拾取。
- Gmsh 捆绑/FFI/嵌入 FLTK 或 `drawInCurrentContext`；IGES/IGS 输入；二阶单元与 recombine（仅导入已有 `.msh` 支持 Quad4/Hex8）。
- 原生 macOS 系统菜单栏（首版窗口内 `MenuBar`；后续按需 `muda`）。
- Mac App Store 分发、内置自动更新、首版之外的 Windows/Linux 打包、分发与可移植性验证（后续跟进）、universal/Intel 构建。
- CI/签名自动化作为当前交付门槛；首版打包图标最终美术资产。

## Further Notes

- 依据 ADR-0001…ADR-0009 与 Wayfinder map 的 14 张决策票据；研究/原型分支：`research/gmsh-integration`、`research/gui-stack`、`research/cae-workflow`、`prototype/gmsh-pipeline`、`prototype/ui-layout`（原型代码与 HTML 仅为 primary source，不作为 production 代码直接搬运）。
- 已在 Gmsh 5.0.0-git / macOS arm64 验证：子进程 + 2.2 管道 17/17 通过；`Mesh.SaveAll=1` 会破坏 physical tag（必须 `SaveAll=0` + 显式 `domain` 物理组）；IGES surface-only 已移除；4.2 多物理组转 2.2 会产生重复域单元（校验必须捕获）。Gmsh 4.x 语法与行为未实测；实施时若无法验证 4.x，建议将最低版本提升到实测基线。
- 当前本机无 Developer ID 身份与公证凭据、无 git remote、无 `LICENSE` 文件；首版先本地 ad-hoc `.app`/`.dmg`，公开分发前完成 Public Release Gate；Homebrew Gmsh bottle 当前 arm64-only、minos 27.0，macOS 11–26 兼容性未实测。
- UI 原型选定 Variant A · Classic CAE（28 项浏览器交互断言通过）；生产实现需在 `rust-fem-gui` 的 `ui`/`viewport`/`app` 模块中用 egui/wgpu 重建，不直接复用 HTML/CSS。原型中 C 的平铺 BC/load 表格与 B 的浮动节点探针卡片记录为后续可选增强，不纳入首版。
- 性能目标（100k 域单元、M1 Pro 时序预算）需在实现阶段以合成基准实测验证；默认测试不依赖 GPU 或 Gmsh。
- 许可证与发布文档（`docs/user-testing-guide.md` GUI 章节、发布检查清单、`LICENSE-*`）在当前 map 仅作为实现需求记录，不在本 spec 阶段修改 production 代码或文档。
