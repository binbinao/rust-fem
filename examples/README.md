# `examples` 案例索引

本目录包含可直接运行和验证的 `rust-fem` 示例。每个案例目录都提供：

- `case.json`：求解配置（材料、边界条件、载荷、输出路径；Phase 2 非线性案例另含 `material.model` 与可选 `nonlinear` 求解控制块；Phase 3 相场断裂案例在 `LinearElastic` 材料上另含顶层 `fracture` 配置块与 `nonlinear` 载荷步/交错求解控制块；Phase 4B 壳分析案例含 `material.kind = "Shell"` 与顶层 `shell` 厚度/压力配置块；Phase 4C 接触案例另含顶层 `contact.pairs` 显式主/从边界物理组接触对与 `nonlinear` 载荷步控制块）
- `mesh.msh`（STP 案例为 `plate.msh` / `box.msh`）：已提交的 Gmsh 2.2 ASCII 网格
- `mesh.geo` 或 `*.stp`：网格重新生成脚本或 STEP/STP 导入几何
- `README.md`：英文案例说明与预期结果
- `操作说明.md`：中文逐步操作指引（CLI 与 GUI 说明）

| 案例 | 维度 / 材料 / 单元 | 文件 |
|---|---|---|
| 2D Q4 悬臂梁（线性） | 2D `PlaneStress` / `LinearElastic` / Quad4 | [README.md](cantilever_q4/README.md) · [操作说明.md](cantilever_q4/操作说明.md) |
| 3D Hex8 悬臂梁（线性） | 3D `ThreeDimensional` / `LinearElastic` / Hex8 | [README.md](cantilever_3d/README.md) · [操作说明.md](cantilever_3d/操作说明.md) |
| 2D STP 导入全流程（线性） | 2D `PlaneStress` / `LinearElastic` / Tri3（GUI `Generate Mesh` 从 STP 生成） | [README.md](stp_plate_2d/README.md) · [操作说明.md](stp_plate_2d/操作说明.md) |
| 3D STP 导入全流程（线性） | 3D `ThreeDimensional` / `LinearElastic` / Tet4（GUI `Generate Mesh` 从 STP 生成） | [README.md](stp_box_3d/README.md) · [操作说明.md](stp_box_3d/操作说明.md) |
| 2D Q4 塑性悬臂梁 | 2D `PlaneStrain` / `J2Plasticity` / Quad4（越过屈服） | [README.md](cantilever_plastic_2d/README.md) · [操作说明.md](cantilever_plastic_2d/操作说明.md) |
| 3D Hex8 超弹性块 | 3D `ThreeDimensional` / `NeoHookean` / Hex8（大变形） | [README.md](block_hyperelastic_3d/README.md) · [操作说明.md](block_hyperelastic_3d/操作说明.md) |
| 2D Q4 单边缺口拉伸（SENT，相场断裂） | 2D `PlaneStrain` / `LinearElastic` + `PhaseFieldAT2` / Quad4 | [README.md](sent_phase_field_2d/README.md) · [操作说明.md](sent_phase_field_2d/操作说明.md) |
| 3D Hex8 缺口块（相场断裂） | 3D `ThreeDimensional` / `LinearElastic` + `PhaseFieldAT2` / Hex8 | [README.md](notched_block_phase_field_3d/README.md) · [操作说明.md](notched_block_phase_field_3d/操作说明.md) |
 | 3D 坐标 Q4 四边简支壳板（线性壳，MITC4） | 2D 曲面网格（3D 参考坐标）/ `Shell` / `LinearElastic` / Quad4 MITC4（6 DOF/node） | [README.md](shell_plate_quad4/README.md) · [操作说明.md](shell_plate_quad4/操作说明.md) |
| 2D 双块接触压缩（罚函数 NTS 接触） | 2D `PlaneStrain` / `LinearElastic` / Quad4（自动罚刚度） | [README.md](contact_compression_2d/README.md) · [操作说明.md](contact_compression_2d/操作说明.md) |
| 3D 双块接触压缩（罚函数 NTS 接触） | 3D `ThreeDimensional` / `LinearElastic` / Hex8（显式罚刚度） | [README.md](contact_compression_3d/README.md) · [操作说明.md](contact_compression_3d/操作说明.md) |

> 打开示例工程不需要本机安装 Gmsh；只有重新生成网格（`mesh.geo`）或从 STP/BREP/.geo 执行 `Generate Mesh`、导入/转换其他 Gmsh 4.x/二进制/CAD 网格时才需要外部 Gmsh CLI >= 4.0。STP 示例的 `plate.msh` / `box.msh` 与 `case.json` 已提交，可直接打开或运行 CLI；如用其他 Gmsh 版本重新生成 STP 网格，OCC 实体 tag 可能变化，请按几何位置重新选择物理组并同步 `case.json`。
>
> Phase 2 的非线性示例（`cantilever_plastic_2d`、`block_hyperelastic_3d`）与 Phase 3 的相场断裂示例（`sent_phase_field_2d`、`notched_block_phase_field_3d`）请使用 CLI 运行：桌面 GUI 仅支持线性弹性分析，打开含 `J2Plasticity` / `NeoHookean` 或顶层 `fracture` 配置块的 `case.json` 时会给出诊断并保持当前工程不变（Phase 3 明确提示 Phase-Field Fracture 仅支持 `rust-fem` CLI）。
>
> Phase 3 示例的 `mesh.msh` 已包含初始裂纹 `Physical Group`（2D 为物理曲线 `crack`，3D 为内部物理曲面 `crack`），直接运行不需要本机 Gmsh。
>
 > Phase 4B 的壳分析示例（`shell_plate_quad4`）同样仅支持 CLI：桌面 GUI 打开含 `material.kind = "Shell"` 或顶层 `shell` 配置块的 `case.json` 会在修改当前工程或写入文件之前给出诊断并安全拒绝（提示壳分析仅支持 `rust-fem` CLI）。壳分析 v1 仅支持线性小变形 Quad4 MITC4 平坦面片壳、6 DOF/node、单层各向同性常厚度、`nodal_forces` 与 `shell.pressure` 载荷；不支持 Tri3/翘曲壳、几何非线性、复合材料、壳-实体耦合、壳接触/相场断裂与壳应力合力输出。直接运行示例不需要本机 Gmsh。
>
> Phase 4C 的接触示例（`contact_compression_2d`、`contact_compression_3d`）仅支持 CLI：桌面 GUI 打开含顶层 `contact` 配置块的 `case.json` 会在修改当前工程或写入文件之前给出诊断并安全拒绝（提示接触分析仅支持 `rust-fem` CLI）。接触 v1 仅支持小应变、无摩擦、小滑动的罚函数节点-线段/面（NTS）接触与显式主/从边界物理组接触对，支持 `LinearElastic` 与 `J2Plasticity`（`PlaneStrain`/`ThreeDimensional`）；不支持摩擦/粘滑、有限滑动、自接触/自动配对、Neo-Hookean、相场断裂、壳接触、J2 `PlaneStress` 接触以及 Lagrange/ALM/mortar 接触。示例 `mesh.msh` 已提交，直接运行不需要本机 Gmsh。
