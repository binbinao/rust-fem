# 24: 节点探针与 Max/Min 极值节点定位

**What to build:** 在 Results 视图点击节点（或点击图例中的 Max/Min 节点）时，高亮该节点并在 Inspector/探针中显示其 0-based 索引、坐标、位移、Nodal von Mises、反力分量与当前字段值；点击空白清除选择。首版只支持节点级结果探针，不做单元拾取或坏单元高亮。

**Blocked by:** 23 — Results 云图与变形显示（字段、缩放、色标、报告、完整性守卫）

**Status:** ready-for-agent

验收标准：

- [ ] Results 节点拾取按当前显示位置（含 Deformed 与缩放变换）在当前场景可见节点中做屏幕空间最近节点扫描（容差内命中，`O(N_surface)` per click）；不重建 BVH，不使用 GPU ID-buffer。
- [ ] 点击节点或图例 Max/Min 节点定位时高亮选中节点并显示探针：0-based 节点索引、原始坐标、位移分量与幅值、Nodal von Mises、反力分量（自由节点为零、约束节点非零）与当前字段值；2D 探针仅 x/y。
- [ ] 点击空白清除选择；过期/无结果状态下禁用节点探针与 Max/Min 定位；不显示坏单元/单元探针。
- [ ] 纯拾取/映射逻辑有 L1 测试（2D/3D、deformed 与 undeformed、容差边界、自由/约束节点反力）；`egui_kittest` 覆盖探针显示、Max/Min 点击切换、点击空白清除；opt-in 视觉验证；默认测试不依赖 GPU/Gmsh。
- [ ] 探针复用 Results 字段缓存与节点位移/反力数据，不在点击时重新计算云图字段；不 panic。
