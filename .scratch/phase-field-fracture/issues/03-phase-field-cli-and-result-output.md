# 03: Phase-Field CLI 分发与结果输出契约

**What to build:** 用户可以直接运行 `rust-fem <case.json>` 求解 Phase-Field Fracture 案例：CLI 根据 `fracture` 配置自动分发，stdout 输出含基础 `AnalysisReport` 与 Phase-Field 载荷步/交错摘要的报告，并按配置写出最终步 VTU 与 JSON；求解或校验失败时非零退出且不写部分输出。现有线性与 Phase 2 CLI 输出保持不变。

**Blocked by:** 02 — 2D PlaneStrain Quad4 基础相场交错求解

**Status:** ready-for-agent

验收标准：

- [ ] CLI 自动识别含 `fracture` 的案例并调用 Phase-Field 求解；无 `fracture` 的线性/Phase 2 案例继续走既有分发，stdout/VTU/JSON 格式与字节兼容性测试通过。
- [ ] Phase-Field CLI stdout 在基础 `AnalysisReport` 字段上输出 `n_load_steps`、`n_staggers`、`n_cutbacks`、`final_load_factor`、`max_damage` 与 `load_steps`（每步含载荷因子、交错次数、最大伤害、相对残差与位移摘要）。
- [ ] 最终步 VTU 包含 `Displacement`、`NodalVonMises` 与 `Damage` 点数据；最终步 JSON 包含 `u_full`、`reaction_sum`、`n_free_dof` 与 `nodal_damage`；不输出 History Field。
- [ ] 求解失败或校验失败时 CLI 返回非零退出状态，不写 VTU/JSON 部分文件；线性/Phase 2 已有成功输出与失败行为回归通过。
- [ ] 输出解析/数值与公共求解结果一致，测试使用显式容差比较浮点值且默认不依赖 GPU/Gmsh。
