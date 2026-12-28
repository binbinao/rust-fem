# 01: 非线性材料模型、配置与校验

**What to build:** 用户可以编写并校验包含非线性材料的 `case.json`（`material.model` 缺省为 `LinearElastic`，支持 `J2Plasticity` 与 `NeoHookean` 及可选 `nonlinear` 块），校验返回稳定错误码；公开材料点 API 能对 J2 做带线性各向同性硬化的返回映射/状态更新，对 Neo-Hookean 计算可压缩 Total Lagrangian 应力与一致切线；旧线性配置、API、CLI 与 GUI 编译/线性回归不受影响。

**Blocked by:** 无（可立即开始）

**Status:** ready-for-agent

验收标准：

- [ ] `MaterialSpec`/配置解析支持 `material.model`（缺省 `LinearElastic`，显式 `LinearElastic` 等价），`J2Plasticity` 支持 `yield_stress`/`hardening_modulus`，`NeoHookean` 复用 `youngs_modulus`/`poisson_ratio`/`kind`；旧线性配置往返兼容，线性序列化不破坏旧字段形状。
- [ ] `case.json` 支持可选 `nonlinear` 块与约定默认值；校验覆盖 `0 < min_increment <= initial_increment <= max_increment <= 1`、`max_iterations >= 1`、`max_steps >= 1`、容差有限且 > 0。
- [ ] 新增稳定校验码：`MATERIAL_YIELD_STRESS_INVALID`、`MATERIAL_HARDENING_MODULUS_INVALID`、`MATERIAL_MODEL_KIND_UNSUPPORTED`、`NONLINEAR_CONFIG_INVALID`、`NONLINEAR_CONFIG_NOT_APPLICABLE`；非线性 `PlaneStress` 被拒绝，线性材料携带 `nonlinear` 块被拒绝，校验收集全部问题。
- [ ] J2 材料点 API 实现小应变三维状态下的率无关 von Mises 线性各向同性硬化返回映射、状态更新与解析一致切线；支持 `hardening_modulus = 0` 理想塑性、二维 `PlaneStrain` 约束与三维状态。
- [ ] Neo-Hookean 材料点 API 实现可压缩 Total Lagrangian 应力/一致切线，拒绝非有限或 `det F <= 1e-14` 的变形梯度且绝不取 `abs`，保证刚体旋转客观性。
- [ ] 配置契约测试覆盖新旧 schema 往返与所有校验错误码；材料点测试覆盖 J2 单轴加载/卸载/再加载与切线有限差分、Neo-Hookean 单轴解析/客观性/切线有限差分；浮点断言使用 `approx`。
- [ ] 既有线性求解 API、CLI 行为与 GUI 既有线性测试全部通过，core 仍保持 GUI/Gmsh-free。
