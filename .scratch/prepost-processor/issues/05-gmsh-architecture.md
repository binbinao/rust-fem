# Gmsh 集成架构与 CAD/网格流水线

Type: grilling
Status: resolved
Blocked by: 01

## Question

基于 [Gmsh 集成机制、许可与 macOS 环境调研](./01-gmsh-research.md) 的一手事实，决定 Gmsh 在前后处理器中的架构位置与首版流水线：

- 集成机制选型：Rust FFI/绑定、直接链接 Gmsh SDK/C API、受控子进程调用 `gmsh` CLI、或嵌入 Gmsh 原生 GUI 的取舍（含许可合规与 macOS 打包影响）。
- 首版几何/网格流水线：支持哪些 CAD 导入格式（如 STEP/IGES/BREP）、Gmsh 自动网格生成参数/流程、已有 `.msh` 导入；Physical Group 如何创建、命名并与边界条件/载荷绑定。
- 网格格式兼容：Gmsh 4.x 与现有 `rust-fem` 的 Gmsh 2.2 ASCII parser 如何衔接（升级 parser、经 Gmsh 转换/写 2.2，或经 API 直接构造 mesh）。
- Gmsh 适配器与 GUI/求解器之间的数据边界与失败处理。

产出：决策记录写入该 ticket 的 `## Answer`；被确认的领域术语更新到 `GLOSSARY.md`；不可逆的架构/许可决策按 ADR 标准写入 `docs/adr/`。

## Answer

### 集成机制与许可边界
- 采用**受控子进程调用 `gmsh` CLI + 文件交换**：`fork/exec` headless `gmsh`，输入 CAD / `.geo` / `.msh` 文件、输出 2.2 ASCII `.msh`，读取 stdout/stderr 日志；不链接 `libgmsh`、不维护 Rust FFI、不嵌入/启动 Gmsh FLTK GUI、不使用 `drawInCurrentContext`。
- 以子进程 + 文件交换隔离 Gmsh GPL-2.0-or-later 的 combined-work 义务；`rust-fem` 自身许可证暂不在本 ticket 决定（当前仓库无 LICENSE，分发前另行补齐）。未来若将 `gmsh` 二进制或其依赖打包进 `.app`，按 GPL 分发义务单独处理（保留在 fog）。
- 依据：Gmsh 官方无 Rust API 且现成绑定均陈旧或与 5.0 错配；Homebrew `libgmsh` 依赖 40 个绝对路径 dylib（约 82.6 MB）且为 arm64/adhoc；FLTK 无法嵌入其他 GUI 工具包；`gmsh` CLI 可 kill、有 exit code、可流式读日志。详见 [Gmsh 集成机制、许可与 macOS 环境调研](./01-gmsh-research.md) 与 `research/gmsh-integration` 分支的 `docs/research/gmsh-integration.md`（查看：`git show research/gmsh-integration:docs/research/gmsh-integration.md`）。

### Gmsh 可执行文件发现与前提
- 首版不捆绑 Gmsh，依赖用户本机已安装 CLI。
- 查找顺序：`RUST_FEM_GMSH` 环境变量覆盖 → `PATH` 中 `gmsh` → macOS `/opt/homebrew/bin/gmsh`、`/usr/local/bin/gmsh`。
- 探测 `gmsh --version` 并解析版本，要求 Gmsh >= 4.0（本机 5.0.0 为验证基线）；缺失、不可执行或版本过低时返回明确诊断，并提示 `brew install gmsh` 或设置 `RUST_FEM_GMSH`。

### 首版 CAD 导入与网格生成范围
- 几何输入支持 STEP/STP、BREP（经 Gmsh OCC 导入，已实测 5.0 CLI 可用）以及 Gmsh 原生 `.geo`；`.msh` 导入见下节。**IGES/IGS 已从首版移除**：原型验证显示 Gmsh/OCC 导出的 IGES 重新导入后仅剩 surfaces（无 Volume），无法作为 3D 实体 CAD 使用（见 [Gmsh 集成最小可行性原型](./09-gmsh-prototype.md)）。
- 2D/3D 自动判定：几何含体积实体 → 3D；仅含面实体 → 2D。
- 首版只生成一阶单元：2D 输出 Tri3、3D 输出 Tet4；不做二阶单元、不做 recombine（Quad4/Hex8 仅通过导入已有 `.msh` 支持）。
- 用户网格参数只暴露全局最大单元尺寸（对应 Gmsh `Mesh.MeshSizeMax` / `-clmax`，默认 auto），其余 Gmsh 选项保持默认。

### MSH 格式兼容与 `.msh` 导入
- 首版保留现有 Gmsh 2.2 ASCII parser 作为 core 唯一 mesh 输入格式，不新增 MSH 4.x/4.2 parser。
- 适配器生成网格强制写 2.2 ASCII：`Mesh.MshFileVersion=2.2`、`Mesh.Binary=0`、`Mesh.SaveAll=0`，并显式创建域物理组（3D `Physical Volume("domain")` / 2D `Physical Surface("domain")`）。**修正原因**：Gmsh 5.0.0 下 `Mesh.SaveAll=1` 会把所有元素的 physical tag 写成 `0`（`$PhysicalNames` 仍在，但 `boundary_cells` 绑定全部失效），已由原型验证（见 [Gmsh 集成最小可行性原型](./09-gmsh-prototype.md)）。
- 导入 `.msh`：2.2 ASCII 直接解析；4.x/二进制自动经 Gmsh CLI 转为临时 2.2 ASCII（转换保留原物理组）后解析；Gmsh 不可用时给出明确错误（提示安装 Gmsh 或导出 2.2）。
- 仅支持一阶单元（Tri3/Quad4/Tet4/Hex8 + 边界 Point/Line2）；高阶或 wedge/pyramid 等类型报明确解析/校验错误。
- MSH2 单物理组限制：生成网格保证每个实体至多属于一个物理组；导入/转换后重复的域单元（相同 `cell_type` + 节点集）视为校验错误，不静默重复组装；同一边界单元属于多个物理组允许（MSH2 所需）。

### Physical Group 创建、命名与绑定
- CAD 生成网格由适配器自动为每个边界实体（维度 `mesh.dim - 1`）创建命名物理组：2D 为 `curve_<entity_tag>`，3D 为 `surface_<entity_tag>`；域单元不要求用于 BC/载荷绑定的物理组，但 MSH2 生成必须显式创建域物理组 `"domain"` 并设 `SaveAll=0`（见上节）。（原型发现：Gmsh 不支持在单个 `.geo` 循环里用动态字符串作为 `Physical` 名称；adapter 需两步执行：`gmsh -0` 探测实体 tags/维度，再生成含字面量物理组名的 `.geo` 执行 `-2`/`-3`。）
- 不为点/更低维实体自动建组（节点级 BC/载荷用节点索引拾取）。
- 导入 `.msh` 保留原有 `$PhysicalNames`；未命名但带 `physical_tag` 的边界单元显示为无名组（`name=None`，序列化为 tag 字符串）；完全没有边界物理组时仍可加载并使用节点级约束/载荷，但组选择不可用。
- 物理组在 GUI 中只读（不提供改名/新建）；绑定 BC/载荷时从边界组列表选择，或在视口拾取边界单元后映射到 `PhysicalGroupRef { dimension, tag, name }` 并高亮同组边界单元。

### 适配器边界、后台执行、取消与失败处理
- 只有应用侧新增的 Gmsh Adapter 调用 `gmsh` CLI；core 求解库保持 Gmsh-free。适配器对外提供 `probe_gmsh`、`generate_mesh(input_geometry, max_element_size, output_path)`、`convert_to_msh22(input_path, output_path)`；`generate_mesh` 内部采用两阶段 CLI（`-0` 探测 → 生成 `.geo` → `-2/-3` 网格），跨边界只传文件路径/参数与 stdout/stderr 文本，不使用 FFI 或共享内存（详见 [Gmsh 集成最小可行性原型](./09-gmsh-prototype.md)）。
- 网格生成/转换在后台线程执行（沿用 ticket 04 的 `std::thread` + channel 模式），UI 不阻塞；进度为不确定进度 + 流式 Gmsh stdout/stderr 日志，不伪造百分比。
- 首版支持取消：kill 子进程并清理临时文件，返回 `Cancelled`；临时文件放系统临时目录；输出 `.msh` 先写临时位置，解析校验成功后再替换项目目标文件；失败或取消时项目与已有网格保持不变。
- 失败以结构化错误返回：`GmshNotFound` / `GmshUnsupportedVersion`、`GmshSpawnFailed`、`GmshNonZeroExit { stage, exit_code, log_tail }`、`MeshParse(FemError)`、`Cancelled`、临时 I/O 错误；GUI 展示阶段、退出码与 stderr 摘要，不 panic。
- 取消能力仅针对 Gmsh 子进程操作，不改变 ticket 04 的 solver 后台线程无取消决定。

### ADR
- [`docs/adr/0003-gmsh-subprocess-file-exchange.md`](../../../docs/adr/0003-gmsh-subprocess-file-exchange.md)
- [`docs/adr/0004-msh-22-compatibility.md`](../../../docs/adr/0004-msh-22-compatibility.md)
