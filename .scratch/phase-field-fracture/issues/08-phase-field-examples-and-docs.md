# 08: Phase-Field 示例与文档

**What to build:** 新增两个可直接运行的 Phase-Field Fracture 示例：2D PlaneStrain Quad4 单边缺口拉伸（SENT）与 3D ThreeDimensional Hex8 带缺口方块；每个示例包含已提交的 Gmsh 2.2 ASCII 网格、`mesh.geo`、`case.json`、`README.md` 与中文 `操作说明.md`。同时更新示例索引、根 README、术语表与 Phase 3 能力/配置/验证/oracle 命令文档，并实际运行 CLI 验证示例输出。

**Blocked by:** 06 — Phase-Field 数值验证与断裂基准；07 — 独立 Python Phase-Field Cross-Oracle

**Status:** ready-for-agent

验收标准：

- [ ] `examples/sent_phase_field_2d/` 包含可复现的 2D `PlaneStrain` Quad4 网格（带初始裂纹 `Physical Group`）、`case.json`、`README.md`、`操作说明.md`；CLI 运行成功并显示载荷步/伤害/报告结果。
- [ ] `examples/notched_block_phase_field_3d/` 包含可复现的 3D `ThreeDimensional` Hex8 网格（带初始裂纹 `Physical Group`）、`case.json`、`README.md`、`操作说明.md`；CLI 运行成功并产生 `Damage`/反力等输出。
- [ ] `examples/README.md`、根 `README.md` 与 `GLOSSARY.md` 更新 Phase 3 能力、配置 schema、运行命令、验证/oracle 命令与路线图；明确 GUI 对 Phase-Field 仅安全拒绝、Phase 3 仅 CLI。
- [ ] 示例网格包含物理组且不依赖本机 Gmsh 运行；`mesh.geo` 可重新生成网格的说明准确；示例 `case.json` 不含无关/失效字段。
- [ ] 所有示例命令与文档预期数值来自实际运行，和最终代码/输出契约一致；默认测试不依赖 GPU/Gmsh。
