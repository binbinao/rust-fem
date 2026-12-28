# 02: 2D PlaneStrain J2 Quad4 基础非线性求解与 CLI

**What to build:** 用户可以对 2D `PlaneStrain` Quad4 的 J2 塑性案例调用公共非线性 API，并通过 `rust-fem <case.json>` 获得最终收敛结果、`Equivalent Plastic Strain` 与每个载荷步摘要；求解实现 Newton–Raphson、回溯线搜索和按 `initial_increment` 的基础载荷步；CLI 自动分发到非线性路径并写出最终步 VTU/JSON，求解失败时不写出部分结果。自适应增量放大、cutback 与状态回滚在下一 ticket 完成。

**Blocked by:** 01 — 非线性材料模型、配置与校验

**Status:** ready-for-agent

验收标准：

- [ ] 新增纯非线性求解 API：不读写文件，接受 `Mesh` + `CaseConfig` 并返回 `NonlinearAnalysisResult`（最终 `u_full`、`reaction_forces`、`nodal_von_mises`、J2 的 `nodal_equivalent_plastic_strain`、`load_steps`、`n_newton_iterations`、`n_cutbacks` 等契约字段）。
- [ ] 支持 2D `PlaneStrain` J2 的 Quad4 内部力与一致切线装配，正确缩放所有 Dead Load 外部载荷与非零 Dirichlet 指定值、保持齐次零约束，并恢复约束反力。
- [ ] 实现 Newton–Raphson 与回溯线搜索；使用约定残差/位移收敛判定、`max_iterations` 与按 `initial_increment` 的基础载荷步；不收敛时返回结构化错误，不产生部分结果。
- [ ] CLI 对 J2 Quad4 非线性案例自动分发，stdout 输出含基础 `AnalysisReport` 字段与 `n_load_steps`/`n_newton_iterations`/`n_cutbacks`/`final_load_factor`/`load_steps` 的 JSON；线性案例输出保持兼容。
- [ ] 非线性 VTU 写出参考构型坐标与最终 `Displacement`、`NodalVonMises`、`EquivalentPlasticStrain`；`output_json` 保留原有键并增加 `nodal_equivalent_plastic_strain`；失败时不写 VTU/JSON。
- [ ] 测试覆盖 Quad4 PlaneStrain J2 的解析/均匀变形基准、Newton 收敛、结果与 VTU/JSON 交叉验证、CLI 分发与失败无输出；浮点断言使用 `approx`，不取 `abs(det_j)`，默认测试不依赖 GPU/Gmsh。
