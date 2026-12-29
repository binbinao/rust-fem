# rust-fem

Rust 实现的 2D/3D 有限元求解器及其桌面前后处理器，Phase 1 为线性弹性，Phase 2 扩展材料与几何非线性，Phase 3 增加相场断裂，Phase 4 增加线性壳（4B）与小应变无摩擦接触（4C）。

## Language

**Pre/Post Processor（前后处理器）**：
驱动 **rust-fem** 求解器的桌面 GUI 前端，覆盖几何与网格准备、材料与工况定义、求解驱动以及结果可视化。
_Avoid_: 前端界面（未限定含义）、Web 前端、Nastran 前端

**Gmsh Integration（Gmsh 集成）**：
将 **Gmsh** 作为几何与网格能力内核纳入 **前后处理器**，用于 CAD 导入、网格生成与网格读写，而非仅在外部独立运行 Gmsh GUI。
_Avoid_: Gmsh 插件、Gmsh 外部工具

**Analysis Case（工况）**：
一份 `case.json` 描述的单一静力分析输入（Phase 1 线弹性、Phase 2 非线性、Phase 3 相场断裂、Phase 4B 线性壳分析或 Phase 4C 接触分析），包含 **Mesh** 路径、单一 **Material**、**Boundary Conditions**、**Loads** 与输出选项；Phase 3 另含可选顶层 `fracture` 配置块；Phase 4B 壳分析另含 `material.kind = "Shell"` 与顶层 `shell` 厚度/压力配置块；Phase 4C 接触分析另含顶层 `contact` 配置块（显式 `Contact Pair` 列表及可选罚刚度）与载荷步控制；一个项目目录对应一个 Analysis Case。
_Avoid_: Project（作为独立领域对象）、Load Case、Subcase

**Mesh（网格）**：
由节点和拓扑 **Cell**（含 **Element**）组成的离散几何，附带用于绑定边界条件与载荷的 **Physical Group**；首版 GUI 中为只读快照，只能通过导入或 Gmsh 重新生成整体替换，替换后既有节点/物理组引用不自动映射，由校验报告指出失效项。
_Avoid_: Geometry、Model（指代网格时）

**Element（单元）**：
属于域维度的有限元单元（`Tri3`、`Quad4`、`Tet4`、`Hex8`），参与刚度与载荷组装。
_Avoid_: Cell（混用）

**Cell（网格拓扑单元）**：
**Mesh** 中的任意拓扑连接（`Point`、`Line2`、`Tri3`、`Quad4`、`Tet4`、`Hex8`），包括仅用于施加边界条件的边界单元。
_Avoid_: Element（混用）

**Physical Group（物理组）**：
Gmsh 中按 `(dimension, tag)` 唯一的拓扑实体分组（可为命名或未命名），用于把 **Mesh** 的边界/点与 **Boundary Conditions**、**Loads** 绑定。
_Avoid_: Entity Group、Boundary Name

**Material（材料）**：
每个 **Analysis Case** 的单一全局材料定义；Phase 1 为各向同性线弹性，Phase 2 扩展为线弹性、**J2 Plasticity** 与 **Neo-Hookean Hyperelasticity**；Phase 3 中 `LinearElastic` 材料可与顶层 `fracture` 配置块组合启用 **Phase-Field Fracture**；Phase 4B 增加 `Shell` 类型，仅允许与 `LinearElastic` 组合并需顶层 `shell` 配置块；Phase 4C 接触仅支持 `LinearElastic`（非壳类型）与 `J2Plasticity`（`PlaneStrain`/`ThreeDimensional`），拒绝 `NeoHookean`、相场断裂、`Shell` 与 J2 `PlaneStress` 接触。
_Avoid_: 材料集、区域材料

**Nonlinear Static Analysis（非线性静力分析）**：
按 **Load Step** 从零加载到总载荷、以 Newton–Raphson 求解静力平衡的分析流程；Phase 2 的 J2 塑性与 Neo-Hookean 超弹性共享该框架。**Phase-Field Fracture** 复用其 **Load Step**、**Load Factor**、**Dead Load** 与 cutback 约定，但以 **Staggered Alternate Minimization** 求解；Phase 4C 的 **Active-Set Contact** 也复用该载荷步、line search、cutback/回滚与结构化失败诊断框架，每次 Newton 迭代刷新活跃接触集。
_Avoid_: 非线性瞬态、显式动力学

**Load Step（载荷步）**：
**Nonlinear Static Analysis** 中一次载荷因子增量的求解尝试；不收敛时通过减少增量并重试当前步完成加载。
_Avoid_: Time Step、Substep（两者混用于瞬态或网格细分时）

**Load Factor（载荷因子）**：
从 0 到 1 的比例因子，同时缩放 **Loads** 与 **Boundary Conditions** 中的非零指定位移；齐次零约束保持为 0。
_Avoid_: Time、Scale

**Dead Load（死载荷）**：
在参考构型上积分、方向和面积/体积权重不随变形改变的外力。
_Avoid_: Follower Load、Pressure

**J2 Plasticity（J2 塑性）**：
小应变、率无关、各向同性硬化的 von Mises 塑性模型，使用返回映射与一致切线；Phase 2 仅支持 `PlaneStrain` 与 `ThreeDimensional`。
_Avoid_: 有限应变塑性、随动硬化、Mises 正交各向异性塑性

**Neo-Hookean Hyperelasticity（Neo-Hookean 超弹性）**：
有限应变、可压缩的 Total Lagrangian 超弹性模型，Phase 2 仅支持 `PlaneStrain` 与 `ThreeDimensional`。
_Avoid_: 不可压缩 Neo-Hookean、Mooney–Rivlin、混合 u-p

**Phase-Field Fracture（相场断裂）**：
Phase 3 的小应变、准静态、线弹性脆性断裂模型，使用连续标量 **Damage Variable** 描述裂纹并带长度尺度正则化；Phase 3 不耦合 **J2 Plasticity** 或 **Neo-Hookean Hyperelasticity**，仅支持 `PlaneStrain` 与 `ThreeDimensional`。
_Avoid_: 局部连续介质损伤、XFEM、内聚区模型、动态断裂、延性损伤

**Damage Variable（损伤变量）**：
**Phase-Field Fracture** 中描述材料退化程度的连续标量场 $d$；$d=0$ 表示完好材料，$d=1$ 表示完全断裂，作为 Analysis Result 的节点场输出。
_Avoid_: Plastic Strain、局部损伤变量、Crack Phase

**Damage Tolerance（损伤容差）**：
**Staggered Alternate Minimization** 中判定相邻交错步 **Damage Variable** 最大变化量是否收敛的阈值。
_Avoid_: Residual Tolerance、Fracture Toughness

**Fracture Length Scale（断裂长度尺度）**：
**Phase-Field Fracture** 中正则化裂纹带宽度 $\ell$ 的参数，必须为有限正数。
_Avoid_: Mesh Size、Characteristic Length

**Critical Energy Release Rate（临界能量释放率）**：
**Phase-Field Fracture** 中控制裂纹表面能量的 $G_c$ 参数，必须为有限正数。
_Avoid_: Fracture Toughness、$K_{Ic}$

**AT2 Phase-Field Model（AT2 相场模型）**：
**Phase-Field Fracture** 的 Phase 3 唯一模型形式，使用裂纹表面密度 $\gamma(d)=\frac{1}{2\ell}d^2+\frac{\ell}{2}|\nabla d|^2$。
_Avoid_: AT1、PF-CZM、内聚区相场模型

**Volumetric-Deviatoric Split（体积-偏量拆分）**：
**Phase-Field Fracture** 中将弹性应变能拆分为拉伸体积/偏量与压缩体积部分，仅对拉伸部分通过 **Damage Variable** 退化的能量分解方式。
_Avoid_: Spectral Split、Isotropic Degradation

**History Field（历史场）**：
**Phase-Field Fracture** 中记录加载历史最大拉伸驱动力的不可逆状态变量，保证损伤不会因卸载而愈合。
_Avoid_: Load History、Damage State

**Residual Stiffness（残余刚度）**：
**Phase-Field Fracture** 退化函数中的小正参数，使完全损伤的积分点仍保留微小刚度以避免系统奇异。
_Avoid_: Penalty Stiffness、Artificial Stiffness

**Staggered Alternate Minimization（交错交替最小化）**：
**Phase-Field Fracture** 中交替求解固定损伤下的位移平衡与固定位移/历史场下的相场方程的求解策略，不使用整体 Newton 耦合求解。
_Avoid_: Monolithic Newton、One-Way Coupling

**Initial Crack（初始裂纹）**：
通过 **Mesh** 的 **Physical Group**（可为物理曲线、物理曲面或 0 维物理点组）标识、其节点在分析中固定为 **Damage Variable** $d=1$ 的预制裂纹或缺口区域。
_Avoid_: Pre-Crack Nodes、Geometric Notch Selector

**Boundary Conditions（边界条件）**：
施加在节点自由度上的固定或指定位移约束（solver 与 `case.json` 层称 `Dirichlet`），可按 **Physical Group** 或单个节点指定。
_Avoid_: Constraint Set、BC Set

**Loads（载荷）**：
作用在模型上的外力集合，由 **Surface Traction**、**Nodal Force** 与 **Body Force** 组成；Phase 4B 壳分析仅支持 **Nodal Force** 与 **Shell Pressure**，非零 **Body Force** 与非空 **Surface Traction** 会被拒绝。
_Avoid_: Force Set、Load Set

**Surface Traction（面载荷）**：
作用在边界单元（2D `Line2`、3D `Tri3`/`Quad4`）上的常向量分布力，绑定到边界维度的 **Physical Group**。
_Avoid_: Pressure（除非明确指均匀法向压力）

**Nodal Force（节点力）**：
作用于单个 **Mesh** 节点的集中力向量；节点采用 0-based 稠密索引。
_Avoid_: Point Load

**Body Force（体力）**：
作用于所有域 **Element** 的单位体积力向量；2D 时 z 分量必须为 0。
_Avoid_: Gravity（仅当其专指重力时）

**Analysis Result（分析结果）**：
一次求解产生的完整结果，包含 **Analysis Report**、全节点位移 `u_full`、约束反力 `reaction_forces` 与节点 **Nodal von Mises** 应力；Phase 3 **Phase-Field Fracture** 结果另含节点 **Damage Variable** 场 `nodal_damage`、各 **Load Step** 摘要以及总交错次数与 cutback 次数；Phase 4B 壳分析结果以每节点 6 自由度（`[u_x, u_y, u_z, θ_x, θ_y, θ_z]`）存储 `u_full` 与 `reaction_forces`，不包含 **Nodal von Mises** 或壳应力合力/内力场；Phase 4C 接触结果另含 **Contact Summary** 与节点 **Contact Pressure** 标量场 `nodal_contact_pressure`（自由/非活跃节点为 0），并在 VTU 中输出 `ContactPressure` 点数据；无 `contact` 的结果省略这些字段以保持 Phase 1–3 输出兼容。
_Avoid_: Output Set、Result File

**Analysis Report（分析报告）**：
求解后的汇总指标（节点/单元/自由度数量、相对残差、全局平衡相对误差、最大位移范数与反力和），用于收敛与平衡校验展示；Phase 4B 壳分析中 `n_total_dof = 6 * n_nodes`，最大位移范数仅取节点平动幅值。
_Avoid_: Report（指代 VTU/JSON 文件时）

**Nodal von Mises（节点 von Mises 应力）**：
按高斯点体积加权、先对节点应力张量分量做平均后再计算的 von Mises 等效应力（仅用于可视化，不用于收敛阶验证）。
_Avoid_: Averaged Stress

**Equivalent Plastic Strain（等效塑性应变）**：
**J2 Plasticity** 中累积的标量塑性应变度量，作为节点场出现在非线性分析结果中。
_Avoid_: Plastic Strain（未限定分量时）、PEEQ（缩写作为 canonical term 时）

**Ad-hoc Build（临时构建）**：
首版 v0.1 用于本地或小范围验证的 macOS `.app` + `.dmg` 产物，仅做 ad-hoc 签名、不公证，不用于公开下载分发。
_Avoid_: Signed Release、Distribution Build

**Public Release Gate（公开发布门禁）**：
首次面向公众或外部分发前必须满足的发布检查集合：许可证补齐、Developer ID 签名、嵌套项逐个签名、`notarytool` 公证与 `stapler staple` 验证，以及公开渠道产物与校验值。
_Avoid_: 发布流程、CI

**Gmsh Prerequisite（Gmsh 外部前提）**：
用户本机已安装且可执行的 Gmsh CLI（>= 4.0），通过 `RUST_FEM_GMSH`、`PATH` 或 Homebrew 路径发现，不随 `.app` 捆绑。
_Avoid_: Gmsh 依赖（指代库时）、Bundled Gmsh

**Shell Element（壳单元）**：
Phase 4B 已实现的线性小变形 Reissner–Mindlin 平坦壳；第一版限定为 Quad4 MITC4、单层各向同性线弹性与每节点 3 平动 + 3 转动（6 DOF/node，含钻孔转动稳定化）；暂不包含 Tri3 壳、几何非线性、复合材料、壳-实体混合或壳接触。
_Avoid_: Plate Element（纯板单元）、Solid-Shell、Cable Element

**Shell Static Analysis（壳静力分析）**：
Phase 4B 中由 `material.kind = "Shell"` 与顶层 `shell` 配置块启用的线性小变形静力分析，以 6 DOF/node 的 Free-DOF 消元与稀疏 Cholesky 求解，输出 CLI 报告、VTU `Displacement`/`Rotation` 与 JSON `u_full`/`reaction_sum`/`n_free_dof`/`shell` 元数据；仅支持 CLI，GUI 安全拒绝，求解失败非零退出且不写部分输出。
_Avoid_: 非线性壳分析、壳动力学、壳接触

**Contact Pair（接触对）**：
由两个边界 **Physical Group** 指定的主/从接触面组；Phase 4 第一版仅支持显式接触对，不支持自接触或自动全局多体配对。
_Avoid_: Contact Set、Body Pair

**Penalty Contact（罚函数接触）**：
Phase 4C 中通过法向接触罚刚度约束不可穿透的无摩擦小变形接触；每对 `Contact Pair` 可显式给出有限正罚刚度，省略时使用 $k_n = 10 E_{\text{ref}}/h_{\text{ref}}$ 自动罚刚度（$E_{\text{ref}} = 2 E_m E_s/(E_m+E_s)$，$h_{\text{ref}}$ 为主边长度或 $\sqrt{\text{主面面积}}$ 最小值）。接触罚函数是接触正则化，不属于 Dirichlet 约束的 penalty 弹簧。
_Avoid_: Penalty Dirichlet、Penalty BC

**Node-to-Segment Contact（节点-线段/面接触）**：
将接触从节点投影到主边界边（2D `Line2`）或面片（3D `Tri3`/`Quad4`）并计算法向间隙的接触离散；Phase 4C 采用无摩擦 NTS（参考构型固定投影与夹紧最近点约定），不使用 mortar 或 Lagrange 乘子。
_Avoid_: Node-to-Node Contact、Mortar Contact

**Mesh Topology（网格拓扑）**：
从 **Mesh** 节点、单元和 **Physical Group** 派生的邻接与几何关系，包括节点↔单元、face/edge↔单元、外法线、面/边尺寸与重复节点查询；不修改原始 Mesh 数据。
_Avoid_: Mesh Geometry（指原始坐标时）、Element Connectivity（仅单元节点列表）

**Small Sliding（小滑动）**：
Phase 4C 接触的几何假设：主面投影、主面外法线与接触配对固定在参考构型，间隙按节点位移近似修正，不在变形后几何上重新搜索或重投影。
_Avoid_: Finite Sliding、Large Sliding

**Active-Set Contact（活跃集接触）**：
Phase 4C 无摩擦接触的求解方式：每次 Newton 迭代根据当前法向间隙刷新活跃接触节点（$g \le 10^{-12}$ 活跃），只对活跃节点施加法向罚反力与罚切线；分离后接触力归零且无拉力。
_Avoid_: Penalty-Only Contact、Mortar Active Set

**Flat Facet Shell（平坦面片壳）**：
**Shell Element** 的几何假设：单个壳单元节点近似共面并拒绝超容差翘曲；相邻单元可形成折板或任意空间定向。
_Avoid_: Warped Shell、Curved Shell

**MITC4（四节点混合插值壳）**：
四节点 Reissner–Mindlin **Shell Element** 的假定横向剪切插值，用于避免剪切锁定；Phase 4 第一版空间积分采用 2×2 Gauss，厚度方向 3 点 Gauss–Legendre，剪切修正系数 5/6。
_Avoid_: Full-Integration Mindlin Shell、DKT Shell

**Drilling Rotation（钻孔转动 / 法向自转）**：
壳节点绕局部/全局法向的转动自由度；Phase 4 通过小幅稳定化刚度约束其奇异性，且不污染刚体模态与膜弯曲响应。
_Avoid_: In-Plane Rotation（歧义）、Twist DOF

**Shell Pressure（壳面压力）**：
作用在 **Shell Element** 中面上的均匀法向载荷；正方向按壳单元节点右手定则定义的局部法线约定。
_Avoid_: Surface Traction（指 3D 实体边界面力时）、Edge Pressure

**Contact Pressure（接触压力）**：
**Penalty Contact** 中活跃接触法向罚反力的标量度量 $p_c = k_n \max(0,-g) \ge 0$；作为节点标量场输出（CLI/JSON `nodal_contact_pressure`、VTU `ContactPressure`）用于诊断接触状态与穿透尺度。
_Avoid_: Contact Stress Tensor、Traction

**Penetration（穿透量）**：
从节点沿参考主面法线方向的侵入间隙量 $p = \max(0,-g)$；罚函数接触中非负穿透对应非零 **Contact Pressure**，最终最大穿透以 `max_penetration` 报告。
_Avoid_: Overlap、Interference（除非明确指几何建模过盈）

**Contact Summary（接触摘要）**：
Phase 4C 接触分析结果中的 `contact` 摘要对象，包含 `n_contact_pairs`、最终 `n_active_contacts`、`max_penetration` 以及按 **Load Step** 对齐的 `load_steps`（每步 `n_active_contacts` 与 `max_penetration`）；在 CLI stdout 与 `output_json` 中与既有非线性报告字段并存，无 `contact` 时不序列化。
_Avoid_: Contact Report、Contact Log

**Primary Workflow（主工作流）**：
**Pre/Post Processor** 的默认分析路径：新建或打开 **Analysis Case** → 从几何生成/导入 **Mesh** → 设置 **Material**、**Boundary Conditions** 与 **Loads** → **Check Model** → **Solve** → 查看 **Analysis Result** / 节点探针 → 保存。Phase 5 的界面结构以该路径为主轴，其他能力为辅助入口。
_Avoid_: 向导流程（暗示不可自由切换）、Onboarding Flow

**Workflow Step（流程步骤）**：
顶部流程步骤条中的高层阶段，Phase 5 固定为 `Mesh`、`Setup`、`Solve`、`Results` 四步；每步可点击跳转并显示阻塞原因，不复用 **Load Step** 这一求解术语。
_Avoid_: Load Step（求解载荷步）、Wizard Page

**Model Outline（模型大纲）**：
左侧按 **Workflow Step** 分组的可折叠导航树，组织 **Mesh** 与 **Physical Group**、**Material**、**Boundary Conditions**、**Loads**、**Results**；选中项驱动右侧 **Inspector**。
_Avoid_: Model Tree（未区分阶段时）、Project Explorer

**Inspector（检查器）**：
右侧上下文属性面板，显示当前 **Model Outline** 选中对象的编辑控件、单位、校验错误与对象级操作。
_Avoid_: Property Grid（仅表格时）、Details Panel

**Start Screen（起始页）**：
未打开 **Analysis Case** 时的起始界面，提供 `New Analysis Case`、`Open Analysis Case`、`Open Example`、`Generate Mesh from STP` 与最近案例入口。
_Avoid_: Home Page、Landing Page

**Diagnostics Drawer（诊断抽屉）**：
可折叠的底部诊断区域，默认不占用主视口高度；显示按严重级别区分的诊断与可操作的目标跳转，与上下文横幅共同承担阻塞原因提示。
_Avoid_: Log Panel（暗示仅原始日志）、Console

**Design Token（设计令牌）**：
Phase 5 统一界面视觉与状态的命名参数集合，包括 spacing、typography、color、focus/disabled/hover 等；主题支持 Dark、Light、System，结果色带保留领域结果语义。
_Avoid_: Theme Variable（仅颜色时）

**Step Blocker（步骤阻塞）**：
**Workflow Step** 尚不满足推进条件时的可操作原因（例如缺少 Mesh、Material 无效、必需 BC 未设置或 Check Model 未通过）；显示在步骤状态、上下文横幅与 Diagnostics Drawer 中，并链接到对应 **Model Outline** / **Inspector** 目标。
_Avoid_: Error Log、Disabled Hint

**Geometry Descriptor（几何描述）**：
由 **Physical Group** 的边界单元坐标与 **Mesh** 包围盒派生的只读几何标签（例如 `Left edge (x≈0)`、`Bottom face (z≈0)`），与原始 Physical Group 名称共同显示；不修改网格，也不作为 `case.json` 的持久化引用 key。
_Avoid_: Group Alias（暗示持久重命名）、Boundary Name

**Viewport Target Pick（视口目标拾取）**：
编辑 **Boundary Conditions** 或 **Loads** 的目标 Physical Group 时，进入仅允许选择维度兼容边界的视口拾取模式；在视口中点击高亮边界并填入当前目标，不再要求用户从名称列表猜测 `curve_*` / `surface_*`。
_Avoid_: Mesh Picking（泛指节点/单元拾取时）、Entity Selector

**Bundled Example（内置示例）**：
随桌面应用资源打包的只读示例集合，在 **Start Screen** 提供 `Open Example` 入口；打开时复制到用户工作目录后再载入 **Analysis Case**，不修改 `.app` 内部资源。
_Avoid_: Sample Project、Demo Case

**Recent Case（最近案例）**：
**Start Screen** 中列出的最近打开的 **Analysis Case** 路径集合（最多 8 项），保存在 `~/Library/Application Support/rust-fem Pre-Post/recent.json`；启动时过滤不存在路径并支持用户清空。
_Avoid_: History、Project List

**Start from CAD/Mesh（从 CAD/网格开始）**：
**Start Screen** 的统一建案入口：先选择新 `case.json` 保存位置，再选择 STEP/STP/BREP/`.geo` 或 `.msh`；CAD 输入可设置 `MeshSizeMax` 并走生成流程，`.msh` 输入走导入流程，成功后打开新工程并进入对应 **Workflow Step**。
_Avoid_: Import Wizard（泛指已有工程导入时）、Quick Project

**Orientation Gizmo（方向指示器）**：
视口右上角的只读方向与视图预设控件，显示 XYZ 方向并提供 Front/Top/Right/Iso 预设视图与 Fit；不改变 **Mesh** 或 **Analysis Case** 数据。
_Avoid_: View Cube（仅立方体样式时）、Coordinate Picker
