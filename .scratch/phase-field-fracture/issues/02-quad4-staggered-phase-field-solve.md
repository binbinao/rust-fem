# 02: 2D PlaneStrain Quad4 基础相场交错求解

**What to build:** 用户可以调用 core 的 Phase-Field Fracture 公共求解 API，对 2D `PlaneStrain` Quad4 网格执行准静态交错相场求解，得到最终位移、反力、基于退化后应力的节点 `Nodal von Mises`、节点 `Damage Variable` 与每个载荷步的交错摘要。求解从初始裂纹固定 $d=1$、历史场为零的状态开始，按比例 `Load Factor` 加载并使用基础载荷步推进；本任务暂不实现自适应增量增长与 cutback 回滚。

**Blocked by:** 01 — Phase-Field 配置、校验与材料点模型

**Status:** ready-for-agent

验收标准：

- [ ] 公共 API 可对 2D `PlaneStrain` Quad4 相场配置返回 `PhaseFieldAnalysisResult`，包含 `report`、`u_full`、`reaction_forces`、退化后 `nodal_von_mises`、`nodal_damage`、每个载荷步的交错次数/最大伤害/残差/位移摘要、`n_staggers` 与 `n_cutbacks`。
- [ ] 初始裂纹 `Physical Group` 节点固定为 $d=1$ 并从相场自由自由度中消去；无初始裂纹组时无固定损伤节点；机械自由自由度 Dirichlet 约束沿用 Free-DOF elimination。
- [ ] 每个载荷步使用交错交替最小化：固定 $d$ 解退化线弹性位移，更新历史场，固定 $u,H$ 解线性相场方程；收敛同时检查力学残差、位移增量与 `damage_tolerance`；超过最大交错步数返回明确失败。
- [ ] 所有 `Loads` 与非零指定位移 `Boundary Conditions` 按 `Load Factor` $\lambda:0\to1$ 缩放且保持 `Dead Load` 语义；初始裂纹固定 $d=1$ 不受载荷缩放影响；无初始裂纹的均匀拉伸/压缩案例满足解析/平衡断言，压缩不产生虚假损伤驱动力。
- [ ] 测试覆盖初始裂纹固定、损坏场 $d\in[0,1]$、刚体位移、对称正定行为、交错收敛与失败路径；默认测试不依赖 GPU/Gmsh，现有 Phase 1/2 求解回归通过。
