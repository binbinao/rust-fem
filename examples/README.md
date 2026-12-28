# `examples` 案例索引

本目录包含可直接运行和验证的 `rust-fem` 示例。每个案例目录都提供：

- `case.json`：求解配置（材料、边界条件、载荷、输出路径；Phase 2 非线性案例另含 `material.model` 与可选 `nonlinear` 求解控制块）
- `mesh.msh`：已提交的 Gmsh 2.2 ASCII 网格
- `mesh.geo`：网格重新生成脚本
- `README.md`：英文案例说明与预期结果
- `操作说明.md`：中文逐步操作指引（CLI 与 GUI 说明）

| 案例 | 维度 / 材料 / 单元 | 文件 |
|---|---|---|
| 2D Q4 悬臂梁（线性） | 2D `PlaneStress` / `LinearElastic` / Quad4 | [README.md](cantilever_q4/README.md) · [操作说明.md](cantilever_q4/操作说明.md) |
| 3D Hex8 悬臂梁（线性） | 3D `ThreeDimensional` / `LinearElastic` / Hex8 | [README.md](cantilever_3d/README.md) · [操作说明.md](cantilever_3d/操作说明.md) |
| 2D Q4 塑性悬臂梁 | 2D `PlaneStrain` / `J2Plasticity` / Quad4（越过屈服） | [README.md](cantilever_plastic_2d/README.md) · [操作说明.md](cantilever_plastic_2d/操作说明.md) |
| 3D Hex8 超弹性块 | 3D `ThreeDimensional` / `NeoHookean` / Hex8（大变形） | [README.md](block_hyperelastic_3d/README.md) · [操作说明.md](block_hyperelastic_3d/操作说明.md) |

> 打开示例工程不需要本机安装 Gmsh；只有重新生成网格（`mesh.geo`）或导入/生成其他 Gmsh 4.x/二进制/CAD 网格时才需要外部 Gmsh CLI >= 4.0。
>
> Phase 2 的非线性示例（`cantilever_plastic_2d`、`block_hyperelastic_3d`）请使用 CLI 运行：桌面 GUI 仅支持线性弹性分析，打开含 `J2Plasticity` / `NeoHookean` 的 `case.json` 时会给出诊断并保持当前工程不变。
