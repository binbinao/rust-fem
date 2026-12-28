# rust-fem Phase 3 — Phase-Field Fracture Spec

Status: ready-for-agent

## Problem Statement

Phase 1 提供的 `rust-fem` 覆盖线弹性静力分析，Phase 2 已加入 `J2 Plasticity` 与 `Neo-Hookean Hyperelasticity` 的非线性静力求解，但还没有任何损伤或断裂模型：`Analysis Case` 无法表达裂纹驱动力、裂纹表面能量与长度尺度，单元与求解器也无法求解相场断裂耦合问题，结果中没有 **Damage Variable** 场。

用户希望在不破坏 Phase 1/2 的 `case.json`、CLI、库 API 与桌面线性流程的前提下，增加可验证的 **Phase-Field Fracture**：

- 用 **AT2 Phase-Field Model** 描述小应变、准静态、线弹性脆性断裂；
- 用 **Volumetric-Deviatoric Split** 分离拉伸与压缩驱动力；
- 通过 **History Field** 保证损伤不可逆，避免卸载愈合；
- 通过 **Initial Crack** Physical Group 施加预制裂纹；
- 使用 **Staggered Alternate Minimization** 与自适应载荷步/cutback 求解；
- 输出最终 **Damage Variable**、退化后 **Nodal von Mises**、载荷步摘要，并提供独立 Python cross-oracle 与可运行示例。

## Solution

在 `rust-fem` core 新增 **Phase-Field Fracture** 求解路径：

- 现有 `LinearElastic` 材料配合新的可选顶层 `fracture` 配置块启用 Phase-Field Fracture；`PhaseFieldAT2` 是唯一模型形式。
- 相场伤害变量 $d$ 是共享节点上的连续 P1 标量场；外边界取自然边界 $\nabla d\cdot n=0$；可选 `initial_crack_group` 绑定一个 `Physical Group`，其节点固定为 $d=1$。
- 采用标准二次退化 $g(d)=(1-d)^2+k_{\text{res}}$、体积-偏量能量拆分、历史场更新与 AT2 裂纹表面密度。
- 每个载荷步内采用交错交替最小化：力学线性子问题与相场线性子问题交替求解；收敛检查同时覆盖力学残差、位移增量与伤害变化；失败时沿用 Phase 2 的自适应载荷步与 cutback，回滚位移、伤害和历史场。
- 支持 `PlaneStrain`（Tri3/Quad4）与 `ThreeDimensional`（Tet4/Hex8）；`PlaneStress` 的 Phase-Field Fracture 明确拒绝。
- CLI 自动按 `fracture` 配置分发 Phase-Field 求解；最终步 VTU 写出 `Damage` 点数据，JSON 写出 `nodal_damage`；失败时非零退出且不写部分输出。
- 桌面 GUI 对含 `fracture` 的配置安全拒绝，保持 Phase 1/2 线性流程不回归。
- 新增解析/patch/MMS、2D SENT 与 3D 缺口块基准、独立 Python 相场 oracle，以及 2D/3D 示例与文档。

## User Stories

1. 作为一名现有线性或 Phase 2 用户，我希望旧 `case.json`、`LinearElastic`、`J2Plasticity`、`NeoHookean`、CLI 输出与桌面流程保持兼容，以便升级后不修改已有工程与脚本。
2. 作为一名 Phase-Field 用户，我希望在 `LinearElastic` 的 `case.json` 中添加顶层 `fracture` 配置块来选择 `PhaseFieldAT2`，以便启用脆性相场断裂分析。
3. 作为一名用户，我希望 `fracture` 配置要求有限的 `critical_energy_release_rate` 与 `length_scale`，并可选覆盖 `residual_stiffness`、`initial_crack_group` 与 `damage_tolerance`，以便控制断裂参数并获得合理默认值。
4. 作为一名用户，我希望非法断裂参数、未知模型、空或无效的 `initial_crack_group` 在 `validate` 阶段返回稳定错误码，以便尽早修正输入而不是在求解中 panic。
5. 作为一名用户，我希望 `fracture` 只能与 `LinearElastic` 配合；它与 `J2Plasticity`/`NeoHookean` 或 `PlaneStress` 同时出现时被明确拒绝，以便不会悄悄用错误物理模型求解。
6. 作为一名用户，我希望省略 `initial_crack_group` 时允许无预制裂纹的相场案例，提供组名/tag 时把组内节点固定为 $d=1$，且该组也会校验存在性与节点集非空，以便确定性施加初始开裂。
7. 作为一名材料点使用者，我希望 AT2 相场更新使用 $g(d)=(1-d)^2+k_{\text{res}}$、体积-偏量拉伸驱动力和历史场 $H=\max(H_{\text{old}},\psi^+)$，以便压缩不产生虚假损伤驱动力且卸载后损伤不愈合。
8. 作为一名数值用户，我希望相场伤害保持非负且不超过 1，并且刚度矩阵与相场子问题矩阵保持对称正定，以便获得稳定可解的方程与可预测的载荷响应。
9. 作为一名 2D 用户，我希望 2D `PlaneStrain` Quad4 网格可以用 Phase-Field Fracture 求解，得到最终位移、反力、退化后的 `Nodal von Mises` 与节点 `Damage Variable`，以便从最小 2D 案例验证相场流程。
10. 作为一名用户，我希望所有外力（`Surface Traction`、`Nodal Force`、`Body Force`）与非零指定位移 `Boundary Conditions` 按 `Load Factor` $\lambda:0\to1$ 比例加载，全部采用 `Dead Load` 约定，初始裂纹固定 $d=1$ 不受载荷缩放影响，以便与 Phase 2 载荷语义一致。
11. 作为一名用户，我希望每个载荷步内用 `Staggered Alternate Minimization` 交替求解力学与相场线性子问题，并以力学相对残差、位移增量范数与相邻交错步最大伤害变化作为收敛判据，以便可以控制求解精度。
12. 作为一名用户，我希望交错步数超过 `nonlinear.max_iterations` 或子求解失败时触发自适应 cutback，回滚位移、伤害和历史场，并继续尝试更小载荷增量；最终失败时返回含载荷因子、交错/回退次数与原因的结构化错误，以便可靠诊断不收敛。
13. 作为一名用户，我希望 `PlaneStrain` Tri3 与 `ThreeDimensional` Tet4/Hex8 同样支持 Phase-Field Fracture；`PlaneStress` 明确拒绝，以便 2D/3D 四种单元覆盖完整。
14. 作为一名用户，我希望结果返回最终收敛场的 `PhaseFieldAnalysisResult`：基础 `AnalysisReport`、`u_full`、`reaction_forces`、基于退化后应力的 `nodal_von_mises`、`nodal_damage`、每个载荷步摘要、总交错次数与 cutback 次数，以便检查载荷路径与裂纹扩展。
15. 作为一名 CLI 用户，我希望 `rust-fem <case.json>` 自动识别含 `fracture` 的配置并输出包含基础报告、`n_load_steps`、`n_staggers`、`n_cutbacks`、`final_load_factor`、`max_damage` 与 `load_steps` 的报告，以便脚本读取 Phase 3 求解摘要。
16. 作为一名结果消费者，我希望最终步 VTU 写出 `Displacement`、`NodalVonMises` 与 `Damage`，最终步 JSON 写出 `u_full`、`reaction_sum`、`n_free_dof` 与 `nodal_damage`，且不写 `History Field`；同时 Phase 1/2 输出格式保持不变，以便现有后处理继续工作。
17. 作为一名用户，我希望求解失败时不写出部分 VTU/JSON，并以非零状态退出 CLI，以便不会得到伪装成成功结果的文件。
18. 作为一名桌面 GUI 用户，我希望打开含 `fracture` 的 `case.json` 时看到清晰诊断、当前工程保持不变且不写文件，并且线性工程的打开/编辑/保存/Check Model/Solve/Results 全部回归通过，以便不会误用线性流程处理相场配置。
19. 作为一名验证者，我希望测试覆盖拉伸/压缩能量拆分、退化与残余刚度、历史场不可逆、初始裂纹固定 $d=1$、刚体位移、patch、AT2 均匀拉伸解析关系、压缩零驱动力、相场/弹性耦合 MMS 收敛率带，以及 2D SENT 裂纹扩展与 3D 缺口块基准，以便 Phase 3 数值实现可被独立约束。
20. 作为一名验证者，我希望存在独立的 Python 2D Quad4 AT2 交错相场参考实现，并与 Rust CLI 的位移、伤害与反力结果在显式容差内交叉验证，且 Phase 1/2 oracle 继续通过，以便验证不依赖同一实现自证。
21. 作为一名示例用户，我希望有 `sent_phase_field_2d` 与 `notched_block_phase_field_3d` 两个可运行示例，包含网格、`case.json`、`README.md` 与中文 `操作说明.md`，以便直接运行并学习 Phase-Field Fracture。
22. 作为一名维护者，我希望所有新代码遵守现有数值约定：浮点断言使用显式容差，不使用 `abs(det_j)`/`abs(det F)` 掩盖反向单元，Dirichlet 使用自由自由度消去，默认测试不依赖 GPU/Gmsh，以便 Phase 3 可以长期回归验证。

## Implementation Decisions

### 范围与兼容性

- Phase 3 聚焦 core 求解器、`case.json` 校验、CLI、验证/独立 oracle 与示例；桌面 GUI 仅安全拒绝 Phase-Field 配置并保持线性/Phase 2 回归，不新增损伤场编辑、相场求解界面或结果可视化。
- Phase 3 唯一损伤模型是 **Phase-Field Fracture**（AT2、准静态、小应变线弹性、脆性）；局部连续介质损伤、AT1、相场-Plasticity/Neo-Hookean 耦合、动态/疲劳/各向异性断裂均不在范围内。
- Phase-Field Fracture 支持 Tri3、Quad4、Tet4、Hex8 与 `PlaneStrain` / `ThreeDimensional`；`PlaneStress` 在 `validate` 中明确拒绝，线性 `PlaneStress` 保持原行为。
- 既有 `LinearElastic`、`J2Plasticity`、`NeoHookean`、`LinearStaticAnalysis`、`NonlinearStaticAnalysis`、CLI/输出与 GUI 行为不回归。

### 配置 Schema 与校验

`fracture` 是 `case.json` 顶层可选对象，只有与 `material.model = "LinearElastic"`（或省略 `model`）组合时合法：

```json
{
  "material": {
    "youngs_modulus": 210000000000.0,
    "poisson_ratio": 0.3,
    "kind": "PlaneStrain"
  },
  "fracture": {
    "model": "PhaseFieldAT2",
    "critical_energy_release_rate": 2.7,
    "length_scale": 0.015,
    "residual_stiffness": 1e-8,
    "initial_crack_group": "crack",
    "damage_tolerance": 1e-6
  },
  "nonlinear": {
    "initial_increment": 0.05,
    "min_increment": 0.0001,
    "max_increment": 0.1,
    "max_iterations": 100,
    "residual_tolerance": 1e-8,
    "displacement_tolerance": 1e-8,
    "max_steps": 1000
  }
}
```

- `fracture.model` 必填且当前只接受 `"PhaseFieldAT2"`。
- `critical_energy_release_rate` 与 `length_scale` 必填、有限且严格大于 0。
- `residual_stiffness` 可选，默认 `1e-8`，要求有限且 $0<k<1$。
- `initial_crack_group` 可选字符串，按现有 `Physical Group` 名称/tag 规则解析；若指定则必须存在且解析到至少一个节点。
- `damage_tolerance` 可选，默认 `1e-6`，要求有限且严格大于 0。
- `nonlinear` 块复用 Phase 2 的载荷步与机械容差配置（默认值不变）：`max_iterations` 对 Phase-Field 表示最大交错步数，`max_steps` 包含 cutback 重试；载荷增量使用 `initial_increment`、`min_increment`、`max_increment` 与自适应增长/cutback。
- 线性 `LinearElastic` 且没有 `fracture` 时继续拒绝显式 `nonlinear` 块（保持 Phase 2 的 `NONLINEAR_CONFIG_NOT_APPLICABLE`）；有 `fracture` 时允许 `nonlinear` 块。
- 稳定校验错误码至少包括：`FRACTURE_CONFIG_INVALID`（字段/模型非法）、`FRACTURE_NOT_APPLICABLE`（与非线弹性材料组合）、`FRACTURE_PLANE_STRESS_UNSUPPORTED`（与 `PlaneStress` 组合）、`FRACTURE_INITIAL_CRACK_GROUP_INVALID`（初始裂纹组不存在或为空）。`validate` 应收集所有问题，不 fail-fast。
- 序列化保持 Phase 1/2 形状：无 `fracture` 时省略该字段；无 `fracture` 的线性案例继续省略 `model` 与 `nonlinear`。

### 相场本构、离散与初始裂纹

- 弹性刚度使用现有 `LinearElastic` 的 `youngs_modulus`、`poisson_ratio` 与 `kind`（仅 `PlaneStrain`/`ThreeDimensional`）。
- 采用 **Volumetric-Deviatoric Split**：$\psi^+ = \frac{\kappa}{2}\langle\operatorname{tr}\epsilon\rangle_+^2 + \mu\|\operatorname{dev}\epsilon\|^2$，$\psi^- = \frac{\kappa}{2}\langle\operatorname{tr}\epsilon\rangle_-^2$；退化后 $\psi = g(d)\psi^+ + \psi^-$；应力由 $\partial\psi/\partial\epsilon$ 给出，其中压缩体积部分不退化。
- 退化函数：$g(d)=(1-d)^2+k_{\text{res}}$，$g'(d)=-2(1-d)$。
- AT2 裂纹表面密度：$\gamma(d)=\frac{1}{2\ell}d^2+\frac{\ell}{2}|\nabla d|^2$。
- 历史场：在每个积分点记录 $H=\max(H_{\text{old}},\psi^+)$；相场弱形式使用该历史场驱动裂纹演化，保证 $d$ 在卸载时不会减小。
- 相场变量 $d$ 是共享节点上的连续 P1 标量场；外边界自然边界 $\nabla d\cdot n=0$；不提供通用相场 Dirichlet 配置。初始裂纹组节点固定为 $d=1$（自由相场自由度不包含它们）；无初始裂纹组则没有固定 $d$ 节点。
- 相场伤害保持在 $[0,1]$；单元 Jacobian 检查继续使用 `det_j <= 1e-14` 返回错误，不使用 `abs(det_j)` 掩盖反向/退化单元。

### 求解与结果契约

- 每个载荷步内使用 **Staggered Alternate Minimization**：固定当前 $d$ 解线弹性位移（退化的拉伸部分 + 未退化压缩部分），更新历史场 $H$，固定当前 $u,H$ 解线性相场方程，重复直到收敛。
- 交错收敛条件同时检查：力学相对残差 $\le$ `nonlinear.residual_tolerance`、位移增量范数 $\le$ `nonlinear.displacement_tolerance`、相邻交错步最大伤害变化 $\le$ `fracture.damage_tolerance`；超过 `nonlinear.max_iterations` 或子求解失败认为该载荷步失败。
- 载荷步自适应增长、cutback、回滚位移/伤害/历史场与 `max_steps` 复用 Phase 2 约定；最终失败返回结构化错误（至少包含载荷因子、交错/回退次数、残差与原因），不写 VTU/JSON，CLI 非零退出。
- 载荷语义复用 Phase 2：所有 `Loads` 与非零指定位移 `Boundary Conditions` 按 `Load Factor` $\lambda:0\to1$ 缩放；齐次零约束保持为 0；全部为参考构型上的 `Dead Load`；不做随动载荷或循环/非比例载荷历史；初始裂纹固定 $d=1$ 不受载荷缩放影响。
- 新增公开结果类型 `PhaseFieldAnalysisResult`：包含 `report`、`u_full`、`reaction_forces`、基于退化后应力的 `nodal_von_mises`、`nodal_damage`、`load_steps`、`n_staggers` 与 `n_cutbacks`。
- 每个 `PhaseFieldLoadStepSummary` 包含 `load_factor`、交错次数、该步最大伤害、相对残差、位移增量范数与最大位移范数。
- CLI stdout 在基础 `AnalysisReport` 字段上输出 `n_load_steps`、`n_staggers`、`n_cutbacks`、`final_load_factor`、`max_damage` 与 `load_steps`。
- 最终步 VTU 写 `Displacement`、`NodalVonMises` 与 `Damage`；最终步 JSON 写 `u_full`、`reaction_sum`、`n_free_dof` 与 `nodal_damage`；不写历史场。Phase 1/2 输出保持不变。
- CLI 按 `fracture` 是否存在自动分发：无 `fracture` 继续走 Phase 1/2 路径；有 `fracture` 走 Phase 3 路径；校验失败与求解失败均不写部分输出。

### GUI 边界

- 桌面 GUI 打开含 `fracture` 的 `case.json` 时，在修改当前工程与网格之前安全拒绝，显示诊断说明 Phase-Field Fracture 仅支持 CLI，不写文件。
- 线性工程的打开、编辑、保存、Check Model、Solve、Results 与节点探针路径保持 Phase 1/2 行为，不增加 Phase 3 编辑/可视化控件。

### 验证与示例

- 测试通过公共命令/API/CLI 与 GUI `AppState` 外部 seam 驱动；phase-field 本构/积分点行为通过独立材料点 seam 测试；不 mock 私有实现。
- 验证覆盖：体积-偏量驱动（压缩零驱动力）、退化/残余刚度、历史场不可逆、初始裂纹固定 $d=1$、伤害边界与矩阵对称正定、刚体位移、patch、AT2 均匀拉伸解析关系、相场/弹性耦合 MMS 收敛率带、2D SENT 裂纹扩展基准、3D 缺口块基准、交错收敛与 cutback 回滚失败路径、输出/失败不写文件。
- 扩展 `scripts/oracle/verify_oracle.py`：以独立 Python 实现小型 2D Quad4 AT2 交错相场参考，与 Rust CLI 的位移、伤害、反力逐项比较并设置显式容差；保留 Phase 1/2 oracle 检查。
- 新增 2D `sent_phase_field_2d` 与 3D `notched_block_phase_field_3d` 示例（网格、`case.json`、`README.md`、`操作说明.md`），更新 examples 索引、根 README 与术语表。
- 默认测试不依赖 GPU/Gmsh；示例使用已提交的 Gmsh 2.2 ASCII 网格。

## Testing Decisions

- 好测试只断言外部可观察行为与数值契约：配置解析/校验错误码、材料点应力/历史更新、公共求解 API 结果、CLI stdout/VTU/JSON、失败时不落盘、GUI 拒绝行为；不测试私有函数顺序或内部缓存形状。
- Phase-field 材料点测试参考 Phase 2 的 `material_point_contract` 风格：逐状态验证加载/卸载/压缩/历史场，使用 `approx` 显式容差。
- 求解器测试参考 `nonlinear_j2_quad4`、`nonlinear_neo_hookean` 与 `nonlinear_cli`：2D/3D 解析/patch/MMS、SENT/缺口基准、cutback 与输出契约；所有元素/维度组合逐一覆盖。
- GUI 回归参考 `nonlinear_rejection_contract` 与现有 `AppState` 契约测试：打开含 `fracture` 的案例被拒绝、工程状态不变、无文件写出；线性 GUI 全套回归保持通过。
- 独立 Python oracle 参考现有线性 Q4 与 Phase 2 J2/Neo-Hookean oracle 的结构，Python 侧独立实现网格、装配、交错求解与历史更新，不调用 Rust 内部模型。

## Out of Scope

- 局部连续介质损伤模型（Lemaitre、Mazars 等）、AT1、PF-CZM 或内聚区相场模型。
- Phase-Field Fracture 与 J2 Plasticity、Neo-Hookean Hyperelasticity 的耦合；延性/塑性损伤。
- Phase-Field 的 `PlaneStress` 支持、有限应变相场断裂、动力断裂、疲劳、各向异性/混合模式判据、裂纹面接触与摩擦。
- Monolithic Newton 整体耦合求解、线搜索、自动时间步与高阶相场单元。
- History Field 输出、每步全场历史归档、GUI 损伤场编辑/可视化、VTU/JSON 自动导出（GUI 仍只读结果）。
- 1D 单元、自适应网格、XFEM/cohesive zone、裂纹面几何裁剪。
- 循环、非比例或多工况载荷历史；Phase 3 仅支持比例单调加载 $\lambda:0\to1$。

## Further Notes

- 术语以项目 `GLOSSARY.md` 为准：`Phase-Field Fracture`、`AT2 Phase-Field Model`、`Damage Variable`、`Fracture Length Scale`、`Critical Energy Release Rate`、`Residual Stiffness`、`Volumetric-Deviatoric Split`、`History Field`、`Staggered Alternate Minimization`、`Initial Crack`、`Damage Tolerance`。
- 相关范围决策记录在 ADR-0011（Phase 3 Phase-Field Fracture scope）。
- 现有 Phase 1/2 的数值与验证约定继续适用：`approx` 浮点断言、自由自由度 Dirichlet 消去、Voigt/DOF 顺序、无 `abs(det_j)`、默认无 GPU/Gmsh 测试；Phase 2 的 `nonlinear` 自适应载荷步/cutback 机制尽可能复用。
