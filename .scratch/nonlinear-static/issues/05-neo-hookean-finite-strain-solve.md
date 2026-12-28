# 05: Neo-Hookean 有限应变求解与 CLI

**What to build:** `NeoHookean` 案例可以经 `rust-fem <case.json>` 与公共 API 在 Tri3/Quad4/Tet4/Hex8 与 `PlaneStrain`/`ThreeDimensional` 组合上完成有限应变 Total Lagrangian 求解；求解包含材料+几何一致切线、`det F` 有效性守卫、Cauchy `NodalVonMises` 与 `nodal_equivalent_plastic_strain = None`，并正确输出最终步 VTU/JSON。

**Blocked by:** 01 — 非线性材料模型、配置与校验；04 — 2D Tri3 与 3D J2 Tet4/Hex8 覆盖

**Status:** ready-for-agent

验收标准：

- [ ] 非线性单元/装配支持有限应变运动学 `F = I + Grad u`，使用可压缩 Neo-Hookean 材料点应力与解析一致切线（含几何贡献），`PlaneStrain` 正确处理 `F_zz = 1` 与面外应力。
- [ ] 线搜索/求解拒绝非有限或 `det F <= 1e-14` 的试探状态且绝不取 `abs`；最终状态仍无效时返回错误，不生成部分输出。
- [ ] `NeoHookean` 案例经 CLI 自动分发并求解全部四种单元与 `PlaneStrain`/`ThreeDimensional`；结果不写 `EquivalentPlasticStrain`/`nodal_equivalent_plastic_strain`，`NodalVonMises` 基于 Cauchy 应力并按参考体积加权。
- [ ] 测试覆盖 Neo-Hookean 单轴拉伸/压缩解析解、刚体旋转客观性、一致切线有限差分、四种单元 patch 与 Newton 二次收敛、Neo-Hookean 平滑制造解（MMS）L2/H1 收敛率带；全部使用 `approx` 容差。
- [ ] 现有 J2 与线性求解、CLI、VTU/JSON 输出测试全部回归通过。
