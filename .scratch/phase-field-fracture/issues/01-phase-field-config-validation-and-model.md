# 01: Phase-Field 配置、校验与材料点模型

**What to build:** 用户可以在 `LinearElastic` 的 `case.json` 中声明顶层 `fracture` 配置块并得到稳定的校验结果；Phase-Field Fracture 的配置不适用于 J2/Neo-Hookean 或 `PlaneStress` 时会被明确拒绝；同时 core 提供 AT2 相场材料点计算（体积-偏量驱动拆分、退化与残余刚度、历史场更新），供后续求解器复用。既有线性与 Phase 2 配置/API/GUI 行为保持不变。

**Blocked by:** 无（可立即开始）

**Status:** ready-for-agent

验收标准：

- [ ] `case.json` 支持可选 `fracture` 对象，包含 `model: "PhaseFieldAT2"`、必填 `critical_energy_release_rate` 与 `length_scale`、可选 `residual_stiffness`（默认 `1e-8`）、`initial_crack_group` 与 `damage_tolerance`（默认 `1e-6`）；无 `fracture` 时序列化形状与 Phase 1/2 完全一致。
- [ ] `validate` 收集所有非法项并返回稳定错误码：非法字段/未知模型返回 `FRACTURE_CONFIG_INVALID`，与 `J2Plasticity`/`NeoHookean` 组合返回 `FRACTURE_NOT_APPLICABLE`，与 `PlaneStress` 组合返回 `FRACTURE_PLANE_STRESS_UNSUPPORTED`，无效/空 `initial_crack_group` 返回 `FRACTURE_INITIAL_CRACK_GROUP_INVALID`；线性无 `fracture` 时显式 `nonlinear` 块继续返回 `NONLINEAR_CONFIG_NOT_APPLICABLE`。
- [ ] Phase-Field 相场材料点模型可计算体积-偏量拉伸/压缩能量拆分、退化后应力、退化函数及其导数、残余刚度，并按 $H=\max(H_{\text{old}},\psi^+)$ 单调更新历史场，卸载时不愈合且 $d\in[0,1]$。
- [ ] 配置往返、默认值、边界校验（非有限、非正数、非法的 $0<k<1$）和材料点行为均有显式容差测试；不使用 `assert_eq!` 比较浮点数，不使用 `abs` 掩盖非正 Jacobian。
- [ ] 现有线性/Phase 2 配置、校验、CLI 与 GUI 测试保持通过；不引入新的默认 Gmsh/GPU 依赖。
