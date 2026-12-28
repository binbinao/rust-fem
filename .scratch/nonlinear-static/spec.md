# rust-fem Phase 2 — 材料与几何非线性静力分析 Spec

Status: ready-for-agent

## Problem Statement

Phase 1 的 `rust-fem` 只覆盖各向同性线弹性静力分析：`Material` 无法表达屈服后的塑性流动与历史状态，单元与装配只处理小应变线弹性，求解器只做一次线性求解，结果里也没有塑性应变与载荷步信息。

用户希望在不破坏现有线性 `case.json`、CLI、库 API 与桌面线性流程的前提下，进行两类非线性静力分析：

- 小应变 **J2 Plasticity**：金属类材料在超过屈服后产生不可逆塑性变形、卸载回弹和硬化。
- 有限应变 **Neo-Hookean Hyperelasticity**：橡胶类材料在大变形下的几何非线性响应。

现有工具还缺少统一的可验证非线性求解路径：需要可配置的载荷步、Newton–Raphson、线搜索与 cutback，稳定的错误/校验契约，以及可复现的解析、有限差分、独立 Python oracle 与示例验证。

## Solution

在 `rust-fem` core 内新增 **Nonlinear Static Analysis**：J2 塑性与 Neo-Hookean 超弹性共享同一套位移有限元、载荷步与 Newton–Raphson 框架，支持 Tri3、Quad4、Tet4、Hex8 以及 `PlaneStrain` / `ThreeDimensional`；非线性 `PlaneStress` 明确拒绝。

- `case.json` 通过 `material.model` 显式选择材料模型（缺省为 `LinearElastic`），并按需接受可选 `nonlinear` 求解配置块。
- 所有外部 **Loads** 与非零指定位移 **Boundary Conditions** 按 **Load Factor** $\lambda: 0 \to 1$ 比例缩放；载荷全部为 **Dead Load**。
- 非线性求解采用载荷控制、自适应载荷步、Newton–Raphson 与回溯线搜索；失败时回退到上一收敛状态并减小增量，无法收敛时返回结构化错误且不写出部分结果。
- 结果返回最终收敛场的位移、反力、节点 **Nodal von Mises**（有限应变使用 Cauchy 应力）与 J2 的 **Equivalent Plastic Strain**，以及与每个收敛 **Load Step** 的摘要。
- CLI 按材料模型自动分发：线性案例保持原行为，非线性案例输出非线性报告并按配置写出最终步 VTU/JSON。
- 桌面 GUI 保持 Phase 1 线弹性流程不变；打开非线性 `case.json` 时明确拒绝且不修改当前工程。
- 新增 2D J2 与 3D Neo-Hookean 示例及操作说明，并用解析基准、切线有限差分、Newton 收敛、cutback、patch/MMS、独立 Python cross-oracle 验证。

## User Stories

1. 作为一名现有线性用户，我希望旧的 `case.json`、`LinearElastic`、`LinearStaticAnalysis`、CLI 报告、VTU 与 JSON 输出保持兼容，以便升级后不需要修改已有脚本与工程。
2. 作为一名使用 J2 塑性的用户，我希望在 `case.json` 中选择 `J2Plasticity`，填写 `youngs_modulus`、`poisson_ratio`、`kind`（`PlaneStrain` 或 `ThreeDimensional`）、`yield_stress` 与 `hardening_modulus`，以便定义线性各向同性硬化塑性材料。
3. 作为一名使用超弹性的用户，我希望在 `case.json` 中选择 `NeoHookean`，复用 `youngs_modulus`、`poisson_ratio` 与 `kind`，以便定义可压缩 Neo-Hookean 材料而无需额外材料参数。
4. 作为一名用户，我希望不写 `material.model` 时仍按 `LinearElastic` 解析，并让显式 `LinearElastic` 与省略 `model` 等价，以便新旧配置可以互相读取。
5. 作为一名用户，我希望在 `case.json` 中可选地覆盖非线性求解参数（初始/最小/最大增量、最大迭代次数、残差/位移容差、最大步数），缺省值合理，非法组合在校验时报告稳定错误码，以便控制收敛行为而不必改代码。
6. 作为一名用户，我希望非线性材料配 `kind: "PlaneStress"` 时被明确拒绝并得到稳定错误码，以便不会误以为 2D PlaneStress 已被支持。
7. 作为一名用户，我希望非法的屈服应力、硬化模量或非线性配置在校验阶段被完整报告，而不是在求解中途 panic 或静默忽略，以便尽早修正输入。
8. 作为一名 J2 用户，我希望材料点更新使用率无关 von Mises 屈服、线性各向同性硬化与返回映射，并支持加载、卸载、再加载与 `hardening_modulus = 0` 的理想塑性，以便得到物理一致的塑性响应。
9. 作为一名超弹性用户，我希望 Neo-Hookean 采用可压缩 Total Lagrangian 能量、解析一致切线，并在刚体旋转下保持客观性，以便得到大变形几何非线性响应。
10. 作为一名 2D/3D 用户，我希望 Tri3、Quad4、Tet4、Hex8 在 `PlaneStrain` 与 `ThreeDimensional` 下都支持两种非线性本构，以便复用现有网格与分析流程。
11. 作为一名用户，我希望非线性求解从零状态出发，按载荷因子同时缩放所有外部载荷与非零指定位移，并用齐次零约束保持固定边界，以便载荷路径可预测且与线性加载一致。
12. 作为一名用户，我希望当某个载荷步 Newton 不收敛时，求解器恢复上一收敛的位移与塑性状态、减半步长重试，并能触发线搜索拒绝无效的试探状态，以便材料状态不会在回退时被污染。
13. 作为一名用户，我希望 Newton 同时检查自由自由度残差与位移增量，并在线搜索失败、切线求解失败或达到最大迭代/步数时返回包含载荷因子、迭代/回退次数与残差的错误，以便诊断收敛问题。
14. 作为一名用户，我希望非线性求解返回最终收敛的 `AnalysisResult` 语义字段（位移、反力、节点 Cauchy von Mises；J2 另含节点 `Equivalent Plastic Strain`），以及每个收敛载荷步的摘要（载荷因子、迭代次数、最终相对残差、位移增量范数、最大位移），以便检查路径与收敛质量。
15. 作为一名用户，我希望不收敛或达到 `max_steps` 时整个求解失败、不写出 VTU/JSON，并以非零状态退出 CLI，以便不会得到伪装成成功结果的部分输出。
16. 作为一名 CLI 用户，我希望 `rust-fem <case.json>` 按 `material.model` 自动选择线性或非线性求解，非线性 stdout 在原有 `AnalysisReport` 字段上附加载荷步摘要与总迭代/回退计数，以便脚本继续工作并读取路径信息。
17. 作为一名结果消费者，我希望 VTU 保持参考构型节点坐标与最终总位移 `Displacement`，始终写出 `NodalVonMises`，J2 额外写出 `EquivalentPlasticStrain`；`output_json` 保持原有键，J2 额外写出 `nodal_equivalent_plastic_strain`，以便后处理工具消费最终步结果。
18. 作为一名桌面 GUI 用户，我希望打开包含非线性材料的 `case.json` 时看到清晰诊断并保持当前工程不变，而且线性工程的打开/编辑/保存/Solve/Results 行为不回归，以便不会用线性求解器错误处理非线性文件或丢失字段。
19. 作为一名示例用户，我希望有一个 2D PlaneStrain J2 示例和一个 3D Neo-Hookean 大变形示例，每个都包含网格、`case.json`、`README.md` 与中文 `操作说明.md`，以便直接运行并学习非线性流程。
20. 作为一名维护者，我希望 Phase 2 的检查包含解析单轴/循环基准、一致切线有限差分、Newton 二次收敛、cutback、所有支持单元与维度、现有线性回归、独立 Python 非线性 cross-oracle，以及默认无 GPU/无 Gmsh 的测试门禁，以便数值实现可持续验证。

## Implementation Decisions

### 范围与兼容性

- Phase 2 聚焦 core 求解器、`case.json`、CLI、验证与示例；桌面 GUI 只做线性回归与非线性输入的安全拒绝，不实现非线性材料编辑、非线性求解界面或非线性结果可视化。
- 保持 `LinearElastic`、`LinearStaticAnalysis`、`AnalysisResult`、现有线性 `case.json` 字段与线性 CLI/VTU/JSON 输出不变。
- 非线性使用独立的 `NonlinearStaticAnalysis` API；`CaseConfig::material()` 保留为线性兼容入口，并新增按 `material.model` 解析材料模型的能力。
- 非线性支持 `PlaneStrain` 与 `ThreeDimensional`，支持 Tri3、Quad4、Tet4、Hex8；非线性 `PlaneStress` 在 `validate` 中拒绝。
- 不改变现有 core 约定：浮点比较使用 `approx` 容差；单元参考构型 Jacobian 与有限应变变形梯度检查均不使用 `abs`；Dirichlet 约束使用 Free-DOF elimination；2D/3D Voigt 顺序与节点交错 DOF 约定保持与 Phase 1 一致。
- 保留并记录 Phase 1 遗留的 Tri3 3 点求积坐标修正（`src/element/tri3.rs`、`src/assembly/mod.rs`）：将三角参考域上非精确的 3 个积分点修正为二次精确规则的 $(1/6,1/6)$、$(4/6,1/6)$、$(1/6,4/6)$。该修正是 Phase 2 Tet4 三角面边界 Traction 精确积分的前置；线性 2D Tri3 因常应变 B 矩阵与常 Jacobian 结果不受影响，线性 Tet4 的三角面边界 Traction（含非均匀面力）节点分配由此被修正，不属于静默范围扩张。

### 配置与校验

`material` 使用显式判别字段 `model`，缺省为 `LinearElastic`；`model` 取值使用 PascalCase。J2 增加 `yield_stress` 与 `hardening_modulus`，Neo-Hookean 复用公共参数。线性材料序列化时省略 `model` 与 `nonlinear` 字段以保持旧文件形状。示例结构：

```json
{
  "material": {
    "model": "J2Plasticity",
    "youngs_modulus": 2.0e11,
    "poisson_ratio": 0.3,
    "kind": "PlaneStrain",
    "yield_stress": 2.5e8,
    "hardening_modulus": 1.0e9
  },
  "nonlinear": {
    "initial_increment": 0.1,
    "min_increment": 0.0001,
    "max_increment": 0.25,
    "max_iterations": 25,
    "residual_tolerance": 1e-8,
    "displacement_tolerance": 1e-8,
    "max_steps": 1000
  }
}
```

- `nonlinear` 为可选对象，所有字段可使用缺省值：`initial_increment = 0.1`、`min_increment = 1e-4`、`max_increment = 0.25`、`max_iterations = 25`、`residual_tolerance = 1e-8`、`displacement_tolerance = 1e-8`、`max_steps = 1000`。
- 校验规则：`0 < min_increment <= initial_increment <= max_increment <= 1`；`max_iterations >= 1`；`max_steps >= 1`；容差有限且大于 0。
- `LinearElastic` 同时提供 `nonlinear` 块是配置错误，不静默忽略。
- J2 参数规则：`yield_stress` 有限且大于 0；`hardening_modulus` 有限且大于等于 0（`0` 表示理想塑性）。
- 新增稳定校验码：`MATERIAL_YIELD_STRESS_INVALID`、`MATERIAL_HARDENING_MODULUS_INVALID`、`MATERIAL_MODEL_KIND_UNSUPPORTED`、`NONLINEAR_CONFIG_INVALID`、`NONLINEAR_CONFIG_NOT_APPLICABLE`。校验收集所有问题而不是 fail-fast；J2 参数缺失或非法在 `validate` 阶段报告。
- 保留既有 `MATERIAL_KIND_INCOMPATIBLE` 等校验码与 `ValidationIssue` 的 target/detail 模式；GUI 复用同一校验结果。

### 本构模型

**J2 Plasticity**

- 小应变运动学；2D `PlaneStrain` 使用三维应变状态并约束 $\varepsilon_{zz}=\gamma_{yz}=\gamma_{zx}=0$，计算并保留 $\sigma_{zz}$；3D 使用完整 6 分量 Voigt 约定。
- 线性各向同性硬化：$\sigma_y(\bar\varepsilon_p)=\sigma_{y0}+H\bar\varepsilon_p$，采用率无关 von Mises 屈服、关联流动、径向返回映射，更新塑性应变与等效塑性应变。
- 每个单元高斯点维护已提交的内部状态（塑性应变相关分量与等效塑性应变）；Newton 迭代产生试探状态，只有载荷步收敛后才提交；cutback 恢复上一收敛状态。
- 提供解析一致算法切线（algorithmic consistent tangent），用于装配 Newton 切线并保持二次收敛。
- 材料点更新是循环验证的 seam：加载/卸载/再加载与理想塑性行为可在本构层直接验证；公共求解 API/CLI 不引入任意载荷历史，只做比例单调加载。
- 内部状态或应力/切线出现非有限值时返回错误，不 panic。

**Neo-Hookean Hyperelasticity**

- 有限应变 Total Lagrangian 位移格式，采用标准可压缩 Neo-Hookean 能量：

  $$W = \frac{\mu}{2}(\operatorname{tr}C - 3) - \mu \ln J + \frac{\lambda}{2}(\ln J)^2$$

  其中 $F = I + \nabla_X u$、$C = F^T F$、$J = \det F$；$\lambda,\mu$ 由现有 `youngs_modulus` / `poisson_ratio` 推导。
- `PlaneStrain` 使用 $F_{zz}=1$ 且面外剪切为 0 的三维运动学，输出面内应力但保留 $\sigma_{zz}$ 用于 von Mises；3D 使用完整三维运动学。
- 应力采用 Cauchy 应力（由第一 Piola–Kirchhoff 应力经 $F$ 推前）；切线包含材料与几何贡献，保证 Newton 二次收敛。
- 不做等容-体积分解、F-bar、混合 u-p 或近不可压专门处理；采用标准全积分。
- 拒绝非有限或 $\det F \le 1e-14$ 的试探状态，绝不取 `abs(det F)`；线搜索阶段视为无效试探，最终收敛状态仍无效则返回错误。
- 刚体旋转客观性、单轴拉伸/压缩解析响应与一致切线有限差分是必测项。

### 非线性静力求解

- 公共纯 API：`NonlinearStaticAnalysis::solve(&Mesh, &CaseConfig) -> FemResult<NonlinearAnalysisResult>`，不读写文件；便利 `run` 仅在成功后按配置写出 VTU/JSON。
- `NonlinearAnalysisResult` 包含：
  - `report: AnalysisReport`（基础统计与最终状态相对残差、平衡误差、最大位移、反力和）
  - `u_full`（节点交错，最终收敛总位移）
  - `reaction_forces`（节点交错，约束自由度反力，自由自由度为 0）
  - `nodal_von_mises`（最终 Cauchy 应力、参考体积加权节点平均后再求 von Mises）
  - `nodal_equivalent_plastic_strain: Option<Vec<f64>>`（J2 为 `Some`，按参考体积加权平均；Neo-Hookean 为 `None`）
  - `load_steps: Vec<LoadStepSummary>`（每个收敛载荷步）
  - `n_newton_iterations`（所有尝试累计的 Newton 迭代总数，包含被 cutback 的失败尝试）与 `n_cutbacks`（失败回退次数）
- `LoadStepSummary` 包含：`load_factor`、`iterations`、`relative_residual`、`displacement_increment_norm`、`max_displacement_norm`。
- 载荷路径：从 $\lambda=0$、零位移与零塑性状态开始；每个目标 $\lambda_n\in(0,1]$ 缩放所有外部面力/节点力/体力和非零 Dirichlet 指定值；零 Dirichlet 保持 0；载荷在参考构型上积分且不随变形改变方向或权重（Dead Load）。
- 非线性残差与 Newton：
  - 自由自由度残差 $R_f = F_{\mathrm{int},f}(u) - F_{\mathrm{ext},f}(\lambda)$。
  - 相对残差 $r = \|R_f\|_2 / \max(\|F_{\mathrm{ext},f}(\lambda)\|_2, \|R_0\|_2, 10^{-30})$，其中 $R_0$ 是当前载荷步尝试开始时的初始残差。
  - 解约化切线方程 $K_{ff}\,\Delta u_f = -R_f$，使用现有稀疏直接求解器；切线奇异或非正定视为当前载荷步失败并触发 cutback。
  - 采用回溯线搜索：从 $\alpha=1$ 开始按 `1/2` 缩减，要求残差范数有足够下降（Armijo 型条件），拒绝非有限或无效试探状态；找不到可接受步长时该载荷步失败并回退。
  - 收敛需同时满足：$r \le$ `residual_tolerance`，且实际步长增量满足 $\|\Delta u_f\|_2 / \max(\|u_f\|_2, 10^{-30}) \le$ `displacement_tolerance`；若初始残差已满足且无需修正，允许以零增量收敛。
- 增量自适应与回退：
  - 首次增量取 `min(initial_increment, 1)`；每次目标 $\lambda$ 夹紧到剩余载荷因子；接近目标时直接置为 1。
  - 收敛后若本步未经 cutback 且迭代次数不超过 `max_iterations / 2`，下一步增量最多放大 2 倍但不超过 `max_increment`；否则保持当前增量。
  - 失败时恢复上一收敛位移与材料状态，增量减半重试；若减半后低于 `min_increment` 或总尝试步数达到 `max_steps`，返回结构化 `FemError`（包含载荷因子、迭代/回退信息、残差与原因）。
- 最终平衡与反力：
  - 在 $\lambda=1$ 的收敛状态计算约束自由度反力 $F_{\mathrm{int}}-F_{\mathrm{ext}}$，自由自由度反力为 0；`reaction_sum` 为各分量和。
  - 全局平衡相对误差沿用线性公式，但接受阈值与非线性残差容差一致，不与 `1e-8` Newton 收敛目标冲突。
  - 求解失败不写出 VTU/JSON，CLI 非零退出。

### 输出与 CLI

- 线性 CLI、VTU、JSON 输出与 Phase 1 保持兼容。
- 非线性 `rust-fem <case.json>` 自动分发到非线性求解；stdout 为 JSON，在原 `AnalysisReport` 字段上增加：
  - `n_load_steps`
  - `n_newton_iterations`
  - `n_cutbacks`
  - `final_load_factor`（成功时为 1.0）
  - `load_steps`（`LoadStepSummary` 数组）
- 非线性 VTU 写出最终收敛步的参考构型节点坐标与总位移 `Displacement`、`NodalVonMises`；J2 额外写出 `EquivalentPlasticStrain`；Neo-Hookean 不写该数组。
- 非线性 `output_json` 保留 `u_full`、`reaction_sum`、`n_free_dof`；J2 额外写出 `nodal_equivalent_plastic_strain`，Neo-Hookean 不添加该键。
- 输出 helper 共享最终结果写出逻辑；线性路径输出不因重构改变字段、格式与数值。

### 桌面 GUI 边界

- GUI 打开非线性 `case.json` 时，在替换当前工程或写入任何文件之前检测 `material.model`，显示清晰诊断（提示使用 CLI）并保持当前工程不变；不得部分加载或保存丢失字段。
- 线性 GUI 的打开、编辑、保存、Check Model、Solve、Results、节点探针等行为与 Phase 1 完全一致；GUI 继续不读取 VTU/JSON 作为结果来源。

### 示例

- 新增两个可运行示例：一个 2D Quad4 `PlaneStrain` `J2Plasticity` 平面悬臂梁示例（`cantilever_plastic_2d`），单调载荷越过屈服并展示塑性区与 `EquivalentPlasticStrain`；以及一个 3D Hex8 `ThreeDimensional` `NeoHookean` 大变形示例（`block_hyperelastic_3d`）。
- 每个示例包含 `case.json`、网格文件、英文 `README.md` 与中文 `操作说明.md`；更新示例索引。具体几何与载荷参数在实现时确定并用 CLI 实际运行验证。

## Testing Decisions

- 测试原则：只测试外部可观察行为与公共契约，不锁死私有函数；浮点断言使用 `approx`；默认测试不依赖 GPU/Gmsh；`det J` 与 `det F` 相关检查绝不使用 `abs` 掩盖反向单元。
- 主要 seam：
  1. core 外部 seam：`CaseConfig` 解析/序列化、`validate`、`NonlinearStaticAnalysis::solve/run` 与 CLI 输出。
  2. 本构 seam：J2 与 Neo-Hookean 材料点的逐步状态更新、应力、切线；用于直接验证循环加载、客观性与有限差分切线。
  3. GUI 现有应用状态 seam：打开非线性工程的拒绝行为与线性回归。
- 测试覆盖：
  - 配置契约：旧线性配置解析/序列化兼容；J2 与 Neo-Hookean 往返；缺省 `model` 与 `nonlinear` 默认值；非法 J2 参数/非线性配置/PlaneStress/线性材料配 nonlinear 块的稳定错误码。
  - 本构材料点：J2 单轴加载/卸载/再加载（硬化与理想塑性）、等效塑性应变、PlaneStrain/3D、一致切线中心差分；Neo-Hookean 单轴拉伸/压缩解析解、刚体旋转客观性、PlaneStrain/3D、一致切线中心差分、非正 $\det F$ 拒绝。
  - 单元与求解：四种单元在 PlaneStrain/3D 的均匀变形 patch/单轴基准；Newton 二次收敛；线搜索与 cutback 触发、状态回滚；非零 Dirichlet 比例缩放；Dead Load 面力/节点力/体力；反力与全局平衡；不收敛/最大迭代/最大步数失败路径；J2 状态只在收敛后提交。
  - 解析基准与 MMS：J2 单轴应力–应变与循环解析响应；Neo-Hookean 单轴解析响应；保留现有线性 Lamé/单轴/刚体模式/patch/MMS 收敛率测试；增加 Neo-Hookean 平滑制造解（MMS）L2/H1 收敛率带。
  - 输出与 CLI：线性 CLI/VTU/JSON 不回归；非线性 stdout 字段与 `load_steps` 校验；VTU/JSON 与 `NonlinearAnalysisResult` 数值交叉验证；失败时不产生输出文件。
  - Oracle：扩展现有独立 Python cross-oracle（`numpy`/`scipy` 从零实现），覆盖 J2 单轴循环与 Neo-Hookean 单轴并与 Rust 结果交叉比较；保持现有线性 oracle 回归通过。
  - GUI：打开非线性 `case.json` 得到诊断且当前工程不变；Phase 1 的线性 GUI 契约测试继续通过。
  - 示例：运行两个示例 CLI，校验退出状态、关键报告字段、VTU/JSON 字段与文档命令一致。
- 既有 prior art：项目已有配置契约、校验契约、结果契约、解析基准、刚体模式、patch test、MMS、CLI smoke、独立 Python oracle 与 GUI kittest 测试，沿用相同结构与容差风格，不新增平行测试框架。

## Out of Scope

- 桌面 GUI 的非线性材料编辑、非线性求解控制、非线性后台求解与非线性结果可视化（GUI 只安全拒绝非线性配置）。
- 非线性 `PlaneStress`（2D 厚度方向 condensation）。
- 有限应变 J2、乘法塑性、随动硬化、温度相关、Voce/Swift/表列硬化曲线与材料软化（`H < 0` 不支持）。
- 其他超弹性模型、等容-体积分解、F-bar/B-bar、混合 u-p、近不可压专门处理与减缩积分。
- Follower pressure/随动载荷；弧长法/Riks/路径跟踪、失稳分支切换、动力松弛。
- 公共 API/CLI 的任意非单调载荷历史或表格加载（循环加载只在本构材料点测试层验证）。
- 结果重启/检查点、每步完整场历史输出、XDMF/时间序列动画、接触/损伤/壳以及 Phase 3/4 功能。
- 新增非线性 GUI 项目格式或改变 `case.json` + `.msh` 的唯一项目格式边界。

## Further Notes

- 术语以项目术语表为准（**Nonlinear Static Analysis**、**Load Step**、**Load Factor**、**Dead Load**、**J2 Plasticity**、**Neo-Hookean Hyperelasticity**、**Equivalent Plastic Strain** 等）。
- 范围与关键取舍记录在 ADR-0010（Phase 2 非线性静力范围与边界）。
- 线性路径、GUI 回归与现有 oracle 必须在每个实现 ticket 中保持通过；不得为非线性引入 GUI/Gmsh 依赖到 core。
