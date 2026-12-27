# 16: 核心集中校验与结构化 ValidationIssue

**What to build:** `rust-fem` 库消费者可调用集中校验入口，一次性拿到所有可静态检测的问题，包括材料/BC/载荷结构问题、域单元 Jacobian（不取绝对值）、重复域单元与载荷引用边界退化；现有 element kernel guard 与 `FemError` 语义保持不变。

**Blocked by:** 无（可立即开始）

**Status:** resolved

验收标准：

- [ ] `validate(&Mesh, &CaseConfig) -> Vec<ValidationIssue>`（空 vec 表示合法）收集所有静态问题且不 fail-fast；`ValidationIssue` 包含稳定 `code`、`severity`、`message` 与 `target`（字段、节点、单元、物理组、BC/Load 等实体定位）。
- [ ] 覆盖材料参数与 `mesh.dim` 兼容性、Poisson 范围、2D z=0、物理组解析/维度（`surface_tractions` 仅 boundary 维组）、node/分量越界、值有限性、约束冲突与无域单元等结构性规则。
- [ ] 遍历全部域单元在所有 Gauss 点的 `det_j`，按 `!det_j.is_finite() || det_j <= 1e-14` 判定（绝不取 `abs`），收集所有失败单元并附带 `CellType`、0-based 稠密域单元索引、节点索引与 `det_j`。
- [ ] 重复域单元（相同 `cell_type` + 相同节点集合）报告校验错误，不静默重复；同一边界单元属于多个物理组保持允许。
- [ ] 对 `surface_tractions` 引用的边界单元检查退化（零长度 `Line2`、零面积 `Tri3`/`Quad4`）并产生对应结构化问题；不自动修复或缩放网格。
- [ ] 保留 `FemError::NegativeJacobian { element_id, det_j }` 现有语义（`element_id = Cell.id`）及 element kernel guard，作为直接调用求解器的防御；现有测试不破坏。
- [ ] 单元/集成测试覆盖每条规则、收集多个问题、2D/3D 两种维度、重复域单元、边界退化与非有限/负/过小 Jacobian；浮点断言使用显式容差。
