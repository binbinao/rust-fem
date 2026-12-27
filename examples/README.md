# `examples` 案例索引

本目录包含可直接运行和验证的 `rust-fem` 示例。每个案例目录都提供：

- `case.json`：求解配置（材料、边界条件、载荷、输出路径）
- `mesh.msh`：已提交的 Gmsh 2.2 ASCII 网格
- `mesh.geo`：网格重新生成脚本
- `README.md`：案例说明与预期结果
- `操作说明.md`：GUI 与 CLI 的逐步操作指引

| 案例 | 维度 / 单元 | 文件 |
|---|---|---|
| 2D Q4 悬臂梁 | 2D `PlaneStress` / Quad4 | [cantilever_q4/操作说明.md](cantilever_q4/操作说明.md) |
| 3D Hex8 悬臂梁 | 3D `ThreeDimensional` / Hex8 | [cantilever_3d/操作说明.md](cantilever_3d/操作说明.md) |

> 打开示例工程不需要本机安装 Gmsh；只有重新生成网格（`mesh.geo`）或导入/生成其他 Gmsh 4.x/二进制/CAD 网格时才需要外部 Gmsh CLI >= 4.0。
