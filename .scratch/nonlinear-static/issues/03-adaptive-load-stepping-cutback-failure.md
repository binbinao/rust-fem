# 03: 自适应载荷步、cutback 状态回滚与失败诊断

**What to build:** 在 02 的 2D `PlaneStrain` J2 Quad4 求解路径上完成耐久性：载荷步收敛后按 `max_increment` 放大增量，失败时把位移与高斯点塑性状态回滚到上一收敛步并减半重试；达到 `min_increment` 或 `max_steps` 时返回包含载荷因子、迭代/回退次数、残差与原因的结构化错误；线搜索会拒绝无效试探状态且不污染已提交状态。

**Blocked by:** 02 — 2D PlaneStrain J2 Quad4 基础非线性求解与 CLI

**Status:** ready-for-agent

验收标准：

- [ ] 载荷步使用 `initial_increment`/`min_increment`/`max_increment`：收敛后按约定规则（未经 cutback 且迭代次数不超过 `max_iterations / 2` 时最多放大 2 倍）增长，不超过 `max_increment`；目标载荷因子夹紧到 1。
- [ ] Newton 迭代或线搜索失败时恢复上一收敛位移与 J2 高斯点已提交状态，增量减半重试；低于 `min_increment` 或总尝试步数达到 `max_steps` 时返回结构化失败错误，包含载荷因子、迭代/回退次数、残差与原因。
- [ ] 线搜索拒绝非有限或无效试探；被拒绝/回退的试探状态不会提交到材料历史；`n_newton_iterations` 统计所有尝试（含失败尝试），`n_cutbacks` 统计回退次数，`load_steps` 只包含收敛步。
- [ ] 测试覆盖：一次或多次 cutback 后收敛并得到正确最终结果与状态、损坏试探触发线搜索拒绝、max_iterations/min_increment/max_steps 失败路径、错误字段可验证；失败仍不写出部分输出。
- [ ] 02 的 Quad4 基础求解、解析/输出测试与线性回归继续全部通过。
