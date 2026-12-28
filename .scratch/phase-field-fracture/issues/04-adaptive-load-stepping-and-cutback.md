# 04: Phase-Field 自适应载荷步、cutback 与状态回滚

**What to build:** 在 2D `PlaneStrain` Quad4 Phase-Field 求解路径上完成自适应载荷步与可靠性：收敛后按规则增大载荷增量（不超过 `max_increment`），交错不收敛或子求解失败时回滚到上一收敛的位移、伤害和历史场并减半重试（不低于 `min_increment`），受 `max_steps` 限制；最终失败返回包含载荷因子、交错/回退次数、残差与原因的结构化错误。CLI 继续成功写最终输出、失败不写部分输出。

**Blocked by:** 03 — Phase-Field CLI 分发与结果输出契约

**Status:** ready-for-agent

验收标准：

- [ ] 每个载荷步收敛后载荷增量按 Phase 2 约定自适应增长并受 `max_increment` 限制；载荷因子不超过 1 且最终达到 1 才成功。
- [ ] 交错超过 `max_iterations`、子求解失败或收敛失败时，状态回滚到上一收敛的位移、`Damage Variable` 与 `History Field`，载荷增量减半重试；不会留下失败试探步的伤害或历史状态。
- [ ] 达到 `min_increment` 仍失败或超过 `max_steps` 时返回结构化错误，错误含载荷因子、交错次数、cutback 次数、残差与原因；CLI 非零退出且不写 VTU/JSON。
- [ ] 结果中的 `load_steps`、`n_staggers`、`n_cutbacks` 与最大伤害摘要准确反映成功的步进与回退历史。
- [ ] 测试覆盖 cutback 触发、伤害/历史场回滚、多次重试、最终失败诊断及失败不落盘；默认不依赖 GPU/Gmsh，现有回归通过。
