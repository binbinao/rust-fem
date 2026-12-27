# 21: Boundary Conditions 与 Loads 编辑及视口选择绑定

**What to build:** 用户可以在树/Inspector 中增改删 flat 列表式 Boundary Conditions 与 Loads（Dirichlet、Surface Traction、Nodal Force、Body Force），并通过视口拾取物理组或节点直接填入表单、看到同组边界高亮；2D/3D 约束随 `mesh.dim` 自动生效。

**Blocked by:**
- 17 — GUI 工作区、Classic CAE 外壳与 Analysis Case 打开/保存/Material 编辑
- 18 — Classic CAE 3D 视口：网格渲染、相机与拾取基础

**Status:** ready-for-agent

验收标准：

- [ ] Boundary Conditions flat 列表支持增/改/删：`group` 或单个 0-based `node` 二选一、分量复选框（2D x/y，3D x/y/z）至少选一、单值 value（默认 0）；`group` 下拉列出 `dimension < mesh.dim` 物理组（展示 dim/tag/name）。
- [ ] Loads：Surface Traction 仅允许 `dimension == mesh.dim - 1` 边界物理组 + 三分量；Nodal Force 仅单个 0-based 节点 + 三分量；Body Force 单一全局向量默认 `[0,0,0]`；所有载荷在 2D 下隐藏/禁用 z 分量并强制为 0。
- [ ] 视口拾取边界单元映射到 `PhysicalGroupRef` 并高亮同组边界单元（被遮挡面以虚线轮廓显示）；节点拾取显示 0-based 节点索引；拾取结果可填入当前编辑表单；物理组只读，不修改/新建名称。
- [ ] 树展示各类 BC/Load 列表项与摘要；形态错误（组/节点越界、维度不匹配、分量全空、非有限值）在表单标错并可在后续 Check Model 同样检出。
- [ ] 编辑成功后 `CaseConfig` 同步更新并标记 dirty；通过统一的 model-changed 入口通知 AppState（若存在旧 Analysis Result 则清除/失效，供后续 Check/Solve ticket 使用）。
- [ ] 更换 Mesh 后旧引用不自动映射，由既有校验逻辑报告失效项；撤销/恢复不做要求。
- [ ] `egui_kittest` 无 GPU 测试覆盖表单增改删、2D/3D 约束、拾取事件填入与高亮状态；不使用真实 `rfd` 或 wgpu；fmt/clippy/test 通过。
