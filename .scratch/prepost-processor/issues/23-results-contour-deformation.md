# 23: Results 云图与变形显示（字段、缩放、色标、报告、完整性守卫）

**What to build:** 求解成功后，用户可在 Results 视图中查看 `Displacement Magnitude`、`Ux`、`Uy`、`Uz`（仅 3D）、`Nodal von Mises` 的线性色标云图与变形显示，切换 Undeformed/Deformed 与 True/Auto/Custom 缩放，调整自动/手动色标范围，查看色标图例与完整 AnalysisReport；任何不完整结果在渲染前被安全拒绝。

**Blocked by:**
- 18 — Classic CAE 3D 视口：网格渲染、相机与拾取基础
- 22 — Check Model / 后台 Solve / 诊断面板与结果失效状态机

**Status:** ready-for-agent

验收标准：

- [ ] Results 面板/Inspector 支持字段选择：`Displacement Magnitude`、`Ux`、`Uy`、`Uz`（仅 3D）、`Nodal von Mises`（直接使用 `AnalysisResult::nodal_von_mises`，不重算/不做单元值）；2D 字段列表不含 `Uz`，无其他应力/应变分量、矢量或动画。
- [ ] 变形显示按 `x_def = x + scale * u`（2D 保留原 z，3D x/y/z）渲染；`Deformed` 默认、`Undeformed` 可切换；缩放模式 `True (1.0)`、`Auto`（`scale = 0.1 * bbox_diagonal / max_disp_norm`，零位移取 1.0）、`Custom` 倍率；显示当前有效倍率；切换字段不改变缩放模式。
- [ ] 色标为线性连续色带（蓝→青→黄→红）；默认自动 `[min,max]`；支持手动词 min/max + 重置自动；图例显示字段名、min/max、SI 单位（位移 m、Nodal von Mises Pa，不做单位换算）；Results 面板显示 AnalysisReport 全字段摘要（节点/单元/自由度、相对残差、全局平衡误差、最大位移范数、反力和）。
- [ ] wgpu 渲染实现：`u32` 索引、节点 `[f32;3]` 位置缓冲、结果标量 `[f32]` 与位移 `[f32;3]` 分缓冲；拓扑仅在 Mesh 替换时重建；字段切换只上传标量缓冲 + 更新色标范围 uniform；缩放/deformed 只更新 uniform；字段结果按需计算一次并缓存 + min/max，随结果/网格替换失效；不在相机移动/重绘时重算。
- [ ] 渲染前完整性守卫：`u_full` 与 `reaction_forces` 长度 `n_nodes * dim`、`nodal_von_mises` 长度 `n_nodes`、`report.n_nodes` 与 `report.n_elements` 匹配、所有值有限；违例显示 Error 诊断并拒绝渲染、不 panic、不部分绘制。
- [ ] GUI 不读取 `.vtu`/`output_json` 回退，不自动导出文件；无结果/stale 状态显示“尚未求解/需重新求解”并禁用 Results 控件。
- [ ] 交叉验证测试：对现有夹具运行 `solve`，验证派生字段（位移幅值、自动缩放因子等）与 VTU/JSON 输出数值一致；纯映射/缩放/范围/守卫逻辑有 L1 测试；GUI 交互有 `egui_kittest` 测试；wgpu 视觉快照为 opt-in；默认测试不依赖 GPU/Gmsh。
