# rust-fem

Rust 实现的 2D/3D 有限元求解器及其桌面前后处理器，Phase 1 为线性弹性，Phase 2 扩展材料与几何非线性，Phase 3 增加相场断裂。

## Language

**Pre/Post Processor（前后处理器）**：
驱动 **rust-fem** 求解器的桌面 GUI 前端，覆盖几何与网格准备、材料与工况定义、求解驱动以及结果可视化。
_Avoid_: 前端界面（未限定含义）、Web 前端、Nastran 前端

**Gmsh Integration（Gmsh 集成）**：
将 **Gmsh** 作为几何与网格能力内核纳入 **前后处理器**，用于 CAD 导入、网格生成与网格读写，而非仅在外部独立运行 Gmsh GUI。
_Avoid_: Gmsh 插件、Gmsh 外部工具

**Analysis Case（工况）**：
一份 `case.json` 描述的单一静力分析输入（Phase 1 线弹性、Phase 2 非线性或 Phase 3 相场断裂），包含 **Mesh** 路径、单一 **Material**、**Boundary Conditions**、**Loads** 与输出选项；Phase 3 另含可选顶层 `fracture` 配置块；一个项目目录对应一个 Analysis Case。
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
每个 **Analysis Case** 的单一全局材料定义；Phase 1 为各向同性线弹性，Phase 2 扩展为线弹性、**J2 Plasticity** 与 **Neo-Hookean Hyperelasticity**；Phase 3 中 `LinearElastic` 材料可与顶层 `fracture` 配置块组合启用 **Phase-Field Fracture**。
_Avoid_: 材料集、区域材料

**Nonlinear Static Analysis（非线性静力分析）**：
按 **Load Step** 从零加载到总载荷、以 Newton–Raphson 求解静力平衡的分析流程；Phase 2 的 J2 塑性与 Neo-Hookean 超弹性共享该框架。**Phase-Field Fracture** 复用其 **Load Step**、**Load Factor**、**Dead Load** 与 cutback 约定，但以 **Staggered Alternate Minimization** 求解。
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
作用在模型上的外力集合，由 **Surface Traction**、**Nodal Force** 与 **Body Force** 组成。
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
一次求解产生的完整结果，包含 **Analysis Report**、全节点位移 `u_full`、约束反力 `reaction_forces` 与节点 **Nodal von Mises** 应力；Phase 3 **Phase-Field Fracture** 结果另含节点 **Damage Variable** 场 `nodal_damage`、各 **Load Step** 摘要以及总交错次数与 cutback 次数。
_Avoid_: Output Set、Result File

**Analysis Report（分析报告）**：
求解后的汇总指标（节点/单元/自由度数量、相对残差、全局平衡相对误差、最大位移范数与反力和），用于收敛与平衡校验展示。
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
