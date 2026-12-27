# Gmsh 集成最小可行性原型

Type: prototype
Status: resolved
Blocked by: 05

## Question

基于 [Gmsh 集成架构与 CAD/网格流水线](./05-gmsh-architecture.md) 的决策，构建一次性（throwaway）最小原型验证“子进程 `gmsh` CLI + 2.2 ASCII 文件交换”管道是否按预期工作：

- 用一份 CAD 几何（STEP/BREP，可辅以 `.geo` 样例）走通：`gmsh` 探测 → CLI 网格生成（自动边界物理组 `curve_<tag>`/`surface_<tag>`，2D Tri3 / 3D Tet4，最大单元尺寸参数，强制 `Mesh.MshFileVersion=2.2`、`Mesh.Binary=0`、`Mesh.SaveAll=1`）→ `rust-fem` 2.2 parser 读取 → 校验可分析。
- 验证导入已有 `.msh`（2.2 直接读取；4.x/二进制经 Gmsh CLI 自动转换为 2.2）、重复域单元校验、Gmsh 缺失/版本过低/非零退出/取消 kill 等失败路径，以及物理组在求解输入中的绑定。
- 记录原型结论与风险；prototype 作为 primary source 保留在 main 之外的 `prototype/<name>` branch，implementation issue 指向它（本 ticket 仅验证，不产出生产代码）。

产出：原型结论写入该 ticket 的 `## Answer`，并链接 prototype branch/asset。

## Answer

### Verdict
子进程 `gmsh` CLI + MSH 2.2 文件交换管道在 **Gmsh 5.0.0-git / macOS arm64** 上验证通过（17/17 项检查通过，运行约 5 秒）。原 ticket 中 **`Mesh.SaveAll=1` 不可用**，已验证替代方案并修订 [Gmsh 集成架构与 CAD/网格流水线](./05-gmsh-architecture.md) 与 ADR-0004；IGES 经原型发现为 surface-only，按用户决定从首版移除。

- **Prototype branch（primary source）**：`prototype/gmsh-pipeline`，commit `4bf82e0`（实现）与 `065b124`（IGES 决定）。
- **主文件**：`prototype/gmsh_pipeline/README.md`、`prototype/gmsh_pipeline/src/main.rs`、`prototype/gmsh_pipeline/Cargo.toml`、`prototype/gmsh_pipeline/fixtures/{box,plate}_geom.geo` + `box.{step,brep,iges}` + `plate.{step,brep}`。
- **查看/复跑**：`git show prototype/gmsh-pipeline:prototype/gmsh_pipeline/README.md`；检出 branch 后 `cargo run --quiet --manifest-path prototype/gmsh_pipeline/Cargo.toml`（需要本机 `gmsh`）。

### 已验证的 happy path
- `plate.step` / `plate.brep` → dim 2，71 节点，112 Tri3，4 个 `curve_*` 边界组 + `domain` 组；`LinearStaticAnalysis::run` 成功（residual `1.159e-14`，`max_u = 9.952e-6`）。
- `box.step` → dim 3，295 节点，900 Tet4，6 个 `surface_*` 边界组 + `domain` 组；solve 成功（residual `4.168e-15`，`max_u = 6.279e-6`）。
- `box.brep` → dim 3，299 节点，918 Tet4，6 个 `surface_*` 边界组 + `domain` 组；solve 成功（residual `4.853e-15`，`max_u = 6.308e-6`）。
- `tests/fixtures/lame_cylinder.msh` 直接解析（9801 节点 / 9600 Quad4 / 5 组）；`lame_cylinder.geo` 经 `gmsh -2 -format msh22` 直接输出并解析一致。
- MSH 4.2 ASCII 与 4.2 二进制：现有 2.2 parser 均拒绝；经 `gmsh <in> -format msh22 -o <out> -save` 转换后解析为 295 节点 / 900 Tet4，`surface_*` 与 `domain` 名称保留。
- 失败路径均按结构化错误分类：缺失 binary（NotFound）、假版本 `3.0.0`（UnsupportedVersion）、假 exit 7（NonZeroExit stage=probe/code=7/log_tail）、损坏 STEP（NonZeroExit stage=probe/code=1）、长时间真实 `gmsh` 网格进程被 `kill()` 终止（SIGKILL，约 1 ms）。

### 关键发现与修正
1. **`Mesh.SaveAll=1` 在 Gmsh 5.0.0 下破坏物理组绑定**：`$PhysicalNames` 已写出，但所有元素 physical tag 为 `0`（`saveall1_breaks_physical_binding` 检查复现：6 个声明组，`boundary_cells` 全部失败）。修正为 `Mesh.SaveAll=0` + 显式域物理组（3D `Physical Volume("domain")` / 2D `Physical Surface("domain")`）+ 边界组 `surface_<tag>` / `curve_<tag>`。已同步修订 ticket 05 与 ADR-0004。
2. **动态物理组名无法在单个 `.geo` 循环中生成**：Gmsh 不支持把字符串变量/`Sprintf` 结果作为 `Physical Surface(name)` 的名称参数，数组语法是 `()` 且 0-based。可行方案是**两阶段 CLI**：`gmsh -0 probe.geo` 用 `Printf("PROTO ...")` 输出维度/实体 tags → adapter 生成字面量 `Physical Surface("surface_<tag>")` / `Physical Curve("curve_<tag>")` 的 `.geo` → `gmsh -2` / `-3` 生成网格。已写入 ticket 05 Answer。
3. **IGES 为 surface-only**：Gmsh/OCC 导出的 `box.iges` 重新导入后无 Volume，仅 6 个 Surface / 24 条 Curve（自动判为 dim 2），不能作为 3D 实体 CAD；按用户决定从首版 CAD 输入移除 IGES/IGS，仅保留 STEP/STP、BREP、`.geo`。
4. **4.2 多物理组 → 2.2 会产生重复域单元**：一个 volume 同时属于两个 Physical Volume 的 4.2 文件转 2.2 后得到 1800 Tet4（900 条重复 connectivity）；现有 parser 会静默加载，原型重复检测捕捉到全部 900 条。ticket 04/05 要求的重复域单元校验必须实现。
5. **`.geo` 输入**：直接 `gmsh -2 -format msh22` 可用；物理组完全由脚本自身声明，adapter 不自动生成（无物理组脚本可加载但无组绑定）。

### 风险与未验证项
- 仅本机 **Gmsh 5.0.0-git / macOS arm64** 验证；Gmsh 4.x 语法与 `SaveAll` 行为未实测（ticket 05 仍要求 >= 4.0，实施时若无法验证 4.x 建议将最低版本提升到实测基线）。
- `.geo` 内嵌脚本安全性/恶意输入、路径/文件名包含引号等边界未覆盖。
- `box.brep` 与 `box.step` 的节点/单元数略有差异（299/918 vs 295/900），均通过求解；不影响管道结论。
