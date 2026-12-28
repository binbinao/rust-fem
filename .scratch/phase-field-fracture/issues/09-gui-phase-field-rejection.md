# 09: 桌面 GUI 安全拒绝 Phase-Field 配置

**What to build:** 桌面 GUI 打开包含 `fracture` Phase-Field 配置的 `case.json` 时，在修改当前工程或写出文件之前显示清晰诊断并拒绝打开，提示使用 CLI；现有线性工程的打开、编辑、保存、Check Model、Solve、Results 与节点探针流程保持不回归。

**Blocked by:** 01 — Phase-Field 配置、校验与材料点模型

**Status:** ready-for-agent

验收标准：

- [ ] GUI 打开含 `fracture` 的案例时被安全拒绝，显示包含 Phase-Field Fracture / CLI 指引的诊断；当前工程、网格、选择状态和未保存修改保持不变，不写任何文件。
- [ ] 线性 `LinearElastic` 工程仍可正常打开；含 `J2Plasticity`/`NeoHookean` 的 Phase 2 拒绝行为保持兼容；含 `fracture` 的配置不会误走线性求解或丢弃 `fracture` 字段。
- [ ] 新增 GUI 契约测试覆盖拒绝前后工程状态/文件不变；现有 GUI 线性回归与节点探针测试全部通过。
- [ ] 默认测试不依赖 GPU/Gmsh；不新增 Phase 3 编辑或可视化控件。
