# 04: 2D Tri3 与 3D J2 Tet4/Hex8 覆盖

**What to build:** J2 非线性求解扩展覆盖 2D `PlaneStrain` Tri3 与 3D `ThreeDimensional` Tet4/Hex8；四种支持单元在对应维度下都可通过公共 API/CLI 完成自适应载荷步求解并输出正确结果，补齐完整 J2 单元/维度与 3D 验证矩阵。

**Blocked by:** 03 — 自适应载荷步、cutback 状态回滚与失败诊断

**Status:** ready-for-agent

验收标准：

- [ ] 非线性装配与切线与 Tri3（2D PlaneStrain）、Tet4/Hex8（3D）兼容，保留现有节点交错与 Voigt 约定，J2 状态按单元高斯点维护。
- [ ] 2D Tri3 与 3D Tet4/Hex8 案例可经 `rust-fem` CLI 求解，stdout、VTU（含 `EquivalentPlasticStrain`）与 JSON 输出契约与 02 一致。
- [ ] 测试覆盖四种单元在 `PlaneStrain`/`ThreeDimensional` 合法组合的均匀变形/patch 与解析基准、3D 约束反力与全局平衡、cutback 状态回滚；全部通过 `approx` 容差。
- [ ] 现有 2D Quad4、线性求解与输出回归测试保持通过，不引入 GPU/Gmsh 依赖。
