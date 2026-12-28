# 07: 非线性示例与文档

**What to build:** 新增两个可直接运行的 Phase 2 示例：`cantilever_plastic_2d`（Quad4、PlaneStrain、J2Plasticity、越过屈服展示塑性区与等效塑性应变）与 `block_hyperelastic_3d`（Hex8、ThreeDimensional、NeoHookean、大变形）；每个示例附带网格、`case.json`、英文 `README.md` 与中文 `操作说明.md`，并更新示例索引与根 README 的 Phase 2 能力/配置/路线图说明。

**Blocked by:** 03 — 自适应载荷步、cutback 状态回滚与失败诊断；05 — Neo-Hookean 有限应变求解与 CLI

**Status:** ready-for-agent

验收标准：

- [ ] `cantilever_plastic_2d` 示例包含有效网格与 `case.json`，经 `cargo run --release --locked -- examples/cantilever_plastic_2d/case.json` 成功运行并展示非零 `EquivalentPlasticStrain` 与合理载荷步摘要。
- [ ] `block_hyperelastic_3d` 示例包含有效网格与 `case.json`，经对应 CLI 命令成功运行并展示有限应变 Neo-Hookean 位移/应力结果与合理载荷步摘要。
- [ ] 两个示例均有 `README.md` 与中文 `操作说明.md`，包含文件清单、CLI/GUI 操作说明（GUI 说明非线性案例由 CLI 运行）与预期报告；`examples/README.md` 索引更新。
- [ ] 根 `README.md` 更新 Phase 2 能力、非线性 `case.json` 配置说明、测试/oracle 与路线图状态；示例预期数值来自实际运行而非手写估算。
- [ ] 现有示例与全部回归测试保持通过。
