# 08: 桌面 GUI 安全拒绝非线性配置与线性回归

**What to build:** 桌面 GUI 打开包含 `J2Plasticity` 或 `NeoHookean` 的 `case.json` 时，在替换当前工程或写入文件之前检测并显示清晰诊断，保持当前工程不变；线性工程的打开、编辑、保存、Check Model、Solve、Results 与节点探针行为完全保持 Phase 1 契约。

**Blocked by:** 01 — 非线性材料模型、配置与校验

**Status:** ready-for-agent

验收标准：

- [ ] GUI 使用新 core schema 正常编译；打开非线性材料 `case.json` 时显示明确诊断（提示使用 CLI）且不替换当前工程、不保存/写出任何文件、不丢失字段。
- [ ] GUI 线性工作流的现有打开/编辑/保存/Check/Solve/Results/节点探针测试全部通过；线性 `case.json` 往返字段与行为不变。
- [ ] 新增 GUI 契约测试覆盖非线性案例拒绝、当前工程保持原状、诊断可见；默认测试不依赖 GPU/Gmsh，`cargo test --workspace` 通过。
- [ ] GUI 继续不读取 VTU/JSON 作为结果来源，不新增非线性编辑/求解/结果界面。
