# Nastran/CAE 前端工作流基线调研

Type: research
Status: resolved

## Question

对照一手来源（官方文档、用户手册、开源项目源码/文档）调研主流 Nastran 前端与开源 CAE 前后处理器的核心工作流与界面结构，为首版工作流与交互设计提供参考：

- Patran / Femap / NX Pre/Post 等 Nastran 前端的典型工作流：模型/工况树、几何与网格、材料属性、边界条件/载荷创建、求解提交与结果浏览。
- 开源对照（如 PrePoMax）如何组织有限元前处理与后处理流程。
- 其中对 2D/3D 线性弹性首版最有参考价值的交互惯例、面板结构与数据展示方式。

产出：带来源引用的调研 Markdown。

## Answer

Findings 保存在一次性分支 `research/cae-workflow` 的 `docs/research/cae-workflow.md`（本地分支，仓库无 remote；查看：`git show research/cae-workflow:docs/research/cae-workflow.md`）。

关键结论：
- 共同布局骨架：Patran、Femap、Simcenter 3D Pre/Post、PrePoMax 均为「左侧模型/工况树 + 中间 3D 视口 + 右侧属性表单 + 底部消息/数据表 + 全局当前集合状态」。
- 数据组织：载荷与边界条件均以命名集合（set）组织，并在 Analysis/Subcase 中引用；区域选择通过「列表/下拉 + 视口拾取高亮」完成；Patran 区分节点平均 Fringe 与单元中心 Element Fill。
- 结果展示惯例：结果工况 → 结果量/分量 → 显示样式（Undeformed/Deformed/Contour/Vector）→ 变形比例（真实/自动/自定义）→ 色带图例（自动/手动 min-max）→ 极值标注与节点/单元探针（ID+值）→ 数据表/导出。
- 对 rust-fem 首版启示：建议 Model / Analysis / Results 三段式左树（Mesh/物理组、Material、BC 集合、Load 集合、Analysis、Results），即使首版只序列化为单个 `case.json`；`node` 类 BC/载荷支持节点拾取并明确 0-based 索引；提交前 Check 校验并展示现有 `AnalysisReport`（残差、全局平衡、反力和）；Results 直接消费现有 `.vtu`（Displacement + NodalVonMises），支持变量下拉、Undeformed/Deformed/Contour、变形比例、色带 min/max、节点探针与极值标注。
- 报告附录提供 Must / Should / Later 优先级表与现有 `case.json` 字段映射。
