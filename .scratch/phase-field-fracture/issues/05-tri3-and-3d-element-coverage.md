# 05: Tri3 与 3D Tet4/Hex8 Phase-Field 覆盖

**What to build:** Phase-Field Fracture 求解扩展到 2D `PlaneStrain` Tri3 与 3D `ThreeDimensional` Tet4/Hex8，补齐相场单元耦合、历史场更新、初始裂纹 `Physical Group`、交错求解、自适应 cutback 与 CLI/VTU/JSON 输出；所有四种单元与 `PlaneStrain` / `ThreeDimensional` 形成完整覆盖，Phase-Field 的 `PlaneStress` 继续明确拒绝。

**Blocked by:** 04 — Phase-Field 自适应载荷步、cutback 与状态回滚

**Status:** ready-for-agent

验收标准：

- [ ] 2D `PlaneStrain` Tri3 与 3D `ThreeDimensional` Tet4/Hex8 均可通过公共 API 与 CLI 求解 Phase-Field Fracture 案例，结果契约与 2D Quad4 一致（`u_full`、反力、退化后 `Nodal von Mises`、`nodal_damage`、载荷步摘要）。
- [ ] 每种单元都有积分点/单元层验证（退化刚度、相场梯度项、历史场、体积-偏量应力），并验证初始裂纹组固定 $d=1$ 与机械/相场 Dirichlet 消去。
- [ ] 2D Tri3 与 3D Tet4/Hex8 的 patch、刚体位移、均匀拉伸/压缩、平衡/反力与 cutback 测试通过；3D 网格的 `Damage` 字段与 VTU/JSON 输出正确。
- [ ] 现有 Phase 1/2 的 Tri3/Quad4/Tet4/Hex8 线性与非线性回归全部通过；`det_j`/变形梯度检查不使用 `abs` 掩盖反向单元，浮点断言使用 `approx` 显式容差。
- [ ] 默认测试不依赖 GPU/Gmsh，无新增外部依赖。
