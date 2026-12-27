# 15: 核心纯求解 API、AnalysisResult 与 case.json 序列化

**What to build:** `rust-fem` 的库消费者可以不触碰文件系统调用纯 `solve`，拿到完整 `AnalysisResult`（`report`、`u_full`、`reaction_forces` 与始终计算的 `nodal_von_mises`）；`CaseConfig` 及 specs 支持完整序列化往返与相对路径保存；CLI 保持原有行为，VTU/JSON 写出 helper 消费同一结果并与求解数值交叉一致。

**Blocked by:** 无（可立即开始）

**Status:** resolved

验收标准：

- [ ] `LinearStaticAnalysis::solve(&Mesh, &CaseConfig) -> FemResult<AnalysisResult>` 只计算不读写文件，返回完整 `AnalysisResult`；`nodal_von_mises` 始终计算并复用现有体积加权平均算法，不重复计算。
- [ ] VTU/JSON 写出拆为独立 helper 并直接消费 `AnalysisResult`（`write_vtu` 使用已有 `nodal_von_mises`）；保留现有 `run` 作为兼容封装（内部调用 `solve` + 按配置写输出）。
- [ ] `CaseConfig`、`MaterialSpec`、`DirichletSpec`、`SurfaceTractionSpec`、`NodalForceSpec` 等支持 `Serialize`/round-trip；新增字段可选 + `#[serde(default)]`，未知字段继续忽略（不启用 `deny_unknown_fields`）。
- [ ] 对称的配置保存 helper 将 `mesh_path`、`output_vtu`、`output_json` 写成相对 `case.json` 目录的路径；加载仍相对 `case.json` 解析；保存/加载往返路径一致。
- [ ] 交叉验证测试：对现有基准或夹具运行 `solve`，解析由 VTU/JSON helper 生成的产物，断言 `u_full` 与 VTU `Displacement`、JSON `u_full` 数值一致，`nodal_von_mises` 与 VTU `NodalVonMises` 数值一致（使用 `approx` 容差）。
- [ ] CLI 与既有集成测试（patch / rigid_body / convergence_mms / analytical_benchmarks / cli_smoke）保持通过；core 仍不引入 GUI/Gmsh 依赖；浮点断言使用显式容差。
