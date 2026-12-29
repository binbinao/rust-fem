# 更新日志

`rust-fem` 的主要变更记录在此文件中。

## 0.7.2 - 2026-12-30

### 新功能
- 新增 `examples/shallow_arch_buckling_3d/`：可在 GUI 打开的 3D 线性弹性浅拱屈曲模态演示，包含两端全固定边界、向下体力、Gmsh 2.2 Tet4 网格（1,872 节点 / 6,930 单元）、CLI 预期结果与中英文操作指南。
- 在示例索引中增加该 3D 浅拱案例条目。

### 说明
- **macOS 要求：** Apple Silicon (arm64)、macOS 11.0 或更高版本，以及外部 Gmsh CLI >= 4.0 用于 MSH 转换、CAD/`.geo`/STP 生成与示例网格重建（`brew install gmsh` 或设置 `RUST_FEM_GMSH`）。
- **临时签名：** v0.7.2 未做 Developer ID 签名与公证。首次启动请右键应用选择 **打开**，或执行 `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"` 清除隔离属性。
- **本次构建：** `CFBundleVersion = 20261229.233307`；`rust-fem-prepost_0.7.2_aarch64.dmg` SHA-256 `e31b0c24885ae90bc40c86b19a6fcdf1fe1c21fa3e4a647b5bf8636de8fc9382`。
- 发布归档附带 SHA-256 校验文件，可使用 `shasum -a 256 -c <file>.sha256` 校验。

## 0.7.1 - 2026-12-29

### 新功能
- 优化 Start Screen 操作行：采用绘制卡片样式、快捷键胶囊、更清晰最近案例项和 Gmsh 就绪徽标。
- Diagnostics Drawer 诊断条目升级为卡片式行布局，并在折叠状态栏显示应用版本号。
- Inspector 键值行改用等宽字体显示数值，并为步骤操作栏和视口工具栏增加边框。

### 说明
- **macOS 要求：** Apple Silicon (arm64)、macOS 11.0 或更高版本，以及外部 Gmsh CLI >= 4.0 用于 MSH 转换、CAD/`.geo`/STP 生成与示例网格重建（`brew install gmsh` 或设置 `RUST_FEM_GMSH`）。
- **临时签名：** v0.7.1 未做 Developer ID 签名与公证。首次启动请右键应用选择 **打开**，或执行 `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"` 清除隔离属性。
- **本次构建：** `CFBundleVersion = 20261229.142622`；`rust-fem-prepost_0.7.1_aarch64.dmg` SHA-256 `787badbf0365a11e8af0a2550353c891b479e367b71914a706a2618381dfc06d`。
- 发布归档附带 SHA-256 校验文件，可使用 `shasum -a 256 -c <file>.sha256` 校验。

## 0.7.0 - 2026-12-29

### 新功能
- **Pre/Post GUI 视觉重构：** 依据 Ardot 参考设计重建工作台视觉系统：白色标题/菜单栏与扁平菜单、紧凑模块页签与彩色运行状态摘要、300px Model Outline 与模型摘要、320px Inspector、白色视口工具栏、深海军蓝渐变视口、紧凑方向指示器与 2D 比例尺，以及状态栏式 Diagnostics Drawer。
- 重做 Start Screen 为双栏卡片布局（快速开始、Recent Cases、Gmsh 状态）；较长的 Recent Case 与 Physical Group 标签仅在视觉上截断，保留完整可访问名称。
- 更新 Dark/Light Design Tokens（浅色工作区 `#F1F4F9`、白色面板、`#E2E8F0` 分隔线、`#0F172A`/`#475569` 文本层级、`#2563EB` 强调色与海军蓝视口渐变），统一按钮、徽标、横幅、可选控件样式与紧凑的 Outline 密度。
- 将视口 Fit 控件统一为视口工具栏中的 `适配视图`，与 Front/Top/Right/Iso 预设并列；方向指示器保留为紧凑深色浮层，2D 比例尺移至右下角。核心求解器、CLI、`case.json`、VTU/JSON 契约均未改动。

### 测试
- 更新 `egui_kittest` 契约测试以适配新主题色板/焦点环、合并后的 Fit 文案、Start Screen 标签、外壳文案与键盘 Tab 顺序；499 项 workspace 测试全部通过。

### 说明
- **macOS 环境要求**：Apple Silicon（arm64）、macOS 11.0 及以上；MSH 转换、CAD/`.geo`/STP 网格生成与重新生成示例网格需外部 Gmsh CLI >= 4.0（`brew install gmsh`，或设置 `RUST_FEM_GMSH`）。
- **ad-hoc 签名**：v0.7.0 未做 Developer ID 签名与公证。首次打开请右键应用选择「打开」，或执行 `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`。
- **更新构建**：`CFBundleVersion = 20261229.133812`；`rust-fem-prepost_0.7.0_aarch64.dmg` SHA-256 为 `779b6d9df1627d857eb72c8b19b5c10d7ad995fffc23ab0553ae0b6d1e064039`。
- 发布包附带 SHA-256 校验文件，可用 `shasum -a 256 -c <file>.sha256` 校验。

## 0.6.0 - 2026-12-29

### 新功能
- **Phase 5 GUI 工作台重构：** 以中文优先的 Pre/Post 工作台外壳替代原扁平工具栏：新增 Start Screen（新建/打开/示例/最近工程/从 CAD/Mesh 开始）、工程名称与保存状态、非阻塞 `Mesh → Setup → Solve → Results` Workflow Stepper、按步骤区分的主操作以及上下文 Step Blocker 横幅。
- 新增按阶段分组的可折叠 Model Outline、分区的 Inspector 表单（内联校验与删除确认）、可折叠 Diagnostics Drawer（按严重级别筛选、Clear 与目标跳转），以及重组为 `显示` / `探针` / `Analysis Report` 的 Results 区域、紧凑图例与 Min/Max 节点导航。
- 新增边界 Physical Group 的 Geometry Descriptor 标签、按名称/描述/维度/标签筛选，以及 Dirichlet 与 Surface Traction 的 `从视口拾取` Viewport Target Pick。
- 新增视口导航控件：Fit、Front/Top/Right/Iso 预设、XYZ 方向指示器，以及 2D XY 坐标轴与尺度参考，同时保留轨道/平移/缩放与 `F` 适配。
- 新增中文优先界面文案（保留 canonical English domain terms）、集中化 UI 字符串、全局快捷键（`Mod+N/O/S/Shift+S`、`Mod+1..4`、`F`、`Esc`）、焦点环与可访问名称。
- 新增 Dark/Light/System Design Tokens、主题/面板/诊断状态持久化、原子 JSON 写入、最近工程记录、随应用打包的 Noto Sans SC CJK 回退字体及 OFL 署名，以及随打包资源附带的三个内置示例。
- 保持核心求解器、CLI、`case.json`、VTU/JSON 契约不变，并保留 GUI 对非线性/相场/壳/接触案例的既有拒绝提示。

### 文档
- 更新 README、`GLOSSARY.md`、示例索引及中文操作说明，补充 Start Screen、工作流步骤条、主题、Physical Group 描述/拾取、结果工作区与快捷键说明。

### 测试
- 新增并迁移 `egui_kittest` 行为契约测试，覆盖工作流外壳/阻塞、Start Screen/示例/最近工程、Outline/Inspector 布局、Physical Group 描述/拾取、Diagnostics Drawer、Results 工作区、视口导航、键盘/可访问性、中文本地化、主题/字体基础与打包资源。
- 新增 opt-in 真实 Gmsh STP 全流程回归测试，默认测试仍不依赖 GPU 或 Gmsh。

### 说明
- **macOS 环境要求**：Apple Silicon（arm64）、macOS 11.0 及以上；MSH 转换、CAD/`.geo`/STP 网格生成与重新生成示例网格需外部 Gmsh CLI >= 4.0（`brew install gmsh`，或设置 `RUST_FEM_GMSH`）。
- **ad-hoc 签名**：v0.6.0 未做 Developer ID 签名与公证。首次打开请右键应用选择「打开」，或执行 `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`。
- **更新构建**：`CFBundleVersion = 20261229.122328`；`rust-fem-prepost_0.6.0_aarch64.dmg` SHA-256 为 `169cface0850d791d916bc8a0022326ae8070fe6f292a195ab7d12e26ee2b36c`。
- 发布包附带 SHA-256 校验文件，可用 `shasum -a 256 -c <file>.sha256` 校验。

## 0.5.2 - 2026-12-29

### 文档
- 新增 2D/3D STP 导入全流程示例（`examples/stp_plate_2d/`、`examples/stp_box_3d/`），包含已提交的 `.stp` 几何、生成的 Gmsh 2.2 网格、保存的 `case.json`、预期 CLI 报告与中文操作说明。
- 更新示例索引与 README，并记录 opt-in 真实 Gmsh 测试命令。

### 测试
- 新增真实 Gmsh 的 STP 端到端测试，覆盖 2D Tri3 与 3D Tet4 示例的 Generate Mesh → 材料/边界/载荷 → Check Model → Solve → Results 探针 → Save 全流程。

### 说明
- **macOS 环境要求**：Apple Silicon（arm64）、macOS 11.0 及以上；MSH 转换、CAD/`.geo`/STP 网格生成与重新生成示例网格需外部 Gmsh CLI >= 4.0（`brew install gmsh`，或设置 `RUST_FEM_GMSH`）。
- **ad-hoc 签名**：v0.5.2 未做 Developer ID 签名与公证。首次打开请右键应用选择「打开」，或执行 `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`。
- **更新构建**：`CFBundleVersion = 20261229.004837`；`rust-fem-prepost_0.5.2_aarch64.dmg` SHA-256 为 `2ccc708c693bb64496266cb1982bceab3196b68ff7444774eb10be0c9cd5ff3b`。
- 发布包附带 SHA-256 校验文件，可用 `shasum -a 256 -c <file>.sha256` 校验。

## 0.5.1 - 2026-12-29

### 文档
- 将 Phase 2–4 示例的 README 与中文操作说明中的 CLI/VTU/JSON 预期输出同步为当前求解器结果（J2 塑性悬臂梁 36 次 Newton 迭代、超弹性与相场载荷步残差、损伤/应力核对值）。
- 补全 `cantilever_3d` README 预期报告中的残差字段。

### 说明
- **macOS 环境要求**：Apple Silicon（arm64）、macOS 11.0 及以上；MSH 转换、CAD/`.geo` 网格生成与重新生成示例网格需外部 Gmsh CLI >= 4.0（`brew install gmsh`，或设置 `RUST_FEM_GMSH`）。
- **ad-hoc 签名**：v0.5.1 未做 Developer ID 签名与公证。首次打开请右键应用选择「打开」，或执行 `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`。
- **更新构建**：`CFBundleVersion = 20261229.002815`；`rust-fem-prepost_0.5.1_aarch64.dmg` SHA-256 为 `2a94f5f492d14c4982d26cbed029921af3f941ab4dfba1d12f98873f9d0f24ba`。
- 发布包附带 SHA-256 校验文件，可用 `shasum -a 256 -c <file>.sha256` 校验。

## 0.5.0 - 2026-12-28

### 新功能
- **Phase 4A 性能基础：** 新增共享 `FemWorkspace`/单元内核、确定性 CSR 稀疏模式与符号 LLT 复用、`rayon` 并行组装/残差、统一边界积分的 `MeshTopology`、可变每节点 DOF 布局，以及可选核心基准工具与基准/验证报告。
- **Phase 4B 线性壳单元：** 新增平面四边形 Quad4 MITC4 壳单元，每节点 6 DOF、单层各向同性厚度、`nodal_forces`/`shell.pressure` 载荷、壳 CLI/VTU/JSON 输出、验证基准（刚体模态、patch test、Navier 板、剪切锁死收敛、MMS）、独立 Python 壳交叉验证、CLI-only GUI 拒绝，以及 `shell_plate_quad4` 示例。
- **Phase 4C 接触力学：** 新增小应变无摩擦小滑移罚函数节点-面（NTS）接触，支持显式主/从边界 Physical Group 对、自动或显式罚刚度、活跃集 Newton 与自适应载荷步/cutback/回滚、`LinearElastic` 与 `J2Plasticity` 支持、接触 CLI/VTU/JSON 输出（`ContactPressure`、`nodal_contact_pressure`、接触摘要）、验证套件、独立 Python 接触交叉验证、CLI-only GUI 拒绝，以及 `contact_compression_2d`/`contact_compression_3d` 示例。
- 新增壳与接触 Analysis Case 的 GUI 拒绝契约测试，同时保持 Phase 1 线性 GUI 工作流不变。

### 文档
- 更新 README、GLOSSARY、项目规则/路线图、示例索引、Phase 4 示例/操作说明以及 Phase 4 验证记录。

### 说明
- **macOS 环境要求**：Apple Silicon（arm64）、macOS 11.0 及以上；MSH 转换、CAD/`.geo` 网格生成与重新生成示例网格需外部 Gmsh CLI >= 4.0（`brew install gmsh`，或设置 `RUST_FEM_GMSH`）。
- **ad-hoc 签名**：v0.5.0 未做 Developer ID 签名与公证。首次打开请右键应用选择「打开」，或执行 `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`。
- **更新构建**：`CFBundleVersion = 20261228.152729`；`rust-fem-prepost_0.5.0_aarch64.dmg` SHA-256 为 `513d4bc7ee47bc97c84f4fb59cc89ce42145b521a4a3985add74d18097a73b03`。
- 发布包附带 SHA-256 校验文件，可用 `shasum -a 256 -c <file>.sha256` 校验。

## 0.4.0 - 2026-12-28

### 新功能
- 新增小应变、准静态 **Phase-Field 断裂**分析：AT2 模型、体积-偏量拉压拆分、带可配置残余刚度的二次退化、不可逆历史场与连续节点 P1 伤害场。
- 支持通过网格 Physical Group 指定初始裂纹（节点固定 `d = 1`）；覆盖 Tri3/Quad4 `PlaneStrain` 与 Tet4/Hex8 `ThreeDimensional`；交错交替最小化结合损伤/力学收敛检查，以及复用 Phase 2 的自适应载荷步与位移/伤害/历史场 cutback 回滚。
- `case.json` 新增附着于 `LinearElastic` 的可选顶层 `fracture` 块（`PhaseFieldAT2`、临界能量释放率、断裂长度尺度、残余刚度、初始裂纹组、伤害容差），并加入稳定校验错误码，拒绝非线性材料、`PlaneStress` 与非法断裂参数。
- CLI 自动分发相场案例并按载荷步/交错/cutback/最大伤害汇总报告；最终步 VTU 包含 `Damage`，JSON 包含 `nodal_damage`，`NodalVonMises` 采用退化后应力；求解失败非零退出且不写部分输出；Phase 1/2 输出保持不变。
- 桌面 GUI 安全拒绝打开含 `fracture` 的 `case.json`，给出清晰诊断与 CLI 指引且不修改当前工程；既有线性与非线性拒绝流程保持正常。
- 新增相场解析/patch/MMS 收敛、矩阵对称正定、负 Jacobian、cutback 回滚、2D 单边缺口拉伸、3D 缺口块、CLI/输出与 GUI 回归测试，并扩展独立 Python 交叉验证，覆盖相场材料、缺口 CLI 与均匀压缩案例。
- 新增可运行示例 `examples/sent_phase_field_2d/` 与 `examples/notched_block_phase_field_3d/`，包含网格、`case.json`、README 与中文操作说明。

### 文档
- 更新 README、GLOSSARY、项目规则/路线图与示例索引，补充 Phase 3 相场能力、配置、验证/oracle 命令与使用说明。

### 说明
- **macOS 环境要求**：Apple Silicon（arm64）、macOS 11.0 及以上；MSH 转换、CAD/`.geo` 网格生成与重新生成示例网格需外部 Gmsh CLI >= 4.0（`brew install gmsh`，或设置 `RUST_FEM_GMSH`）。
- **ad-hoc 签名**：v0.4.0 未做 Developer ID 签名与公证。首次打开请右键应用选择「打开」，或执行 `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`。
- **更新构建**：`CFBundleVersion = 20261228.111902`；`rust-fem-prepost_0.4.0_aarch64.dmg` SHA-256 为 `237b9a2898c061d5f5aaa3b0f4b6a77ccfa03c7a551adfe59ede1cd47b69bf6e`。

## 0.3.0 - 2026-12-28

### 新功能
- 新增非线性静力分析：**J2 塑性**（小应变、率无关 von Mises、线性各向同性硬化、径向返回映射与一致算法切线；支持 `PlaneStrain` Tri3/Quad4 与 `ThreeDimensional` Tet4/Hex8；`hardening_modulus = 0` 为理想塑性）与 **Neo-Hookean 超弹性**（可压缩 Total Lagrangian 有限应变、Cauchy 应力、材料与几何一致切线，并拒绝非正 `det F`；支持 `PlaneStrain` 与 `ThreeDimensional`）。
- 新增载荷控制比例加载非线性求解：自适应载荷步、Newton–Raphson、回溯线搜索、cutback 与材料状态回滚、结构化失败诊断、最终 `Equivalent Plastic Strain` 输出以及每个载荷步摘要。
- `case.json` 扩展 `material.model`（缺省 `LinearElastic`，支持 `J2Plasticity`、`NeoHookean`）与可选 `nonlinear` 求解块，并提供稳定校验错误码；既有线性案例保持兼容，非线性 `PlaneStress` 明确拒绝。
- CLI 按材料模型自动分发线性/非线性案例；非线性报告包含载荷步与收敛摘要，VTU/JSON 输出最终步结果（J2 增加 `EquivalentPlasticStrain` / `nodal_equivalent_plastic_strain`）；失败时非零退出且不写部分输出；线性输出保持不变。
- 桌面 GUI 打开非线性 `case.json` 时显示清晰诊断并安全拒绝，保持当前工程不变；线性 GUI 工作流不变。
- 新增材料点、解析基准、一致切线有限差分、patch/MMS 收敛、cutback/失败、CLI/输出与 GUI 回归测试，并扩展独立 Python 交叉验证，覆盖 J2 循环/均匀与 Neo-Hookean 单轴案例。
- 新增可运行示例 `examples/cantilever_plastic_2d/` 与 `examples/block_hyperelastic_3d/`，包含网格、`case.json`、README 与中文操作说明。

### 修复
- 修正 Tri3 三点积分坐标，使 Tet4 三角面边界载荷积分精确；线性 2D Tri3 结果不变，线性 Tet4 非均匀面力结果得到修正。
- CLI 在线性材料携带 `nonlinear` 块时返回配置错误，不再静默忽略。

### 文档
- 更新 README、GLOSSARY、项目规则/路线图与示例索引，补充 Phase 2 非线性能力、配置、验证/oracle 命令与使用说明。

### 说明
- **macOS 环境要求**：Apple Silicon（arm64）、macOS 11.0 及以上；MSH 转换、CAD/`.geo` 网格生成与重新生成示例网格需外部 Gmsh CLI >= 4.0（`brew install gmsh`，或设置 `RUST_FEM_GMSH`）。
- **ad-hoc 签名**：v0.3.0 未做 Developer ID 签名与公证。首次打开请右键应用选择「打开」，或执行 `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`。
- **更新版产物**：`v0.3.0` macOS 发布资产 SHA-256 `cb09f80e7d26716d6c821d7f5175cf2bb0bdf036d81b39e5136d2339e9a48e27`（`CFBundleVersion=20261228.090117`）。
- 发布包附带 SHA-256 校验文件，可用 `shasum -a 256 -c <file>.sha256` 校验。

## 0.2.2 - 2026-12-28

### 文档
- 将本地 `docs/` 目录从 Git 跟踪中移除，并把 `/docs/` 加入 `.gitignore`；本地文档仍保留在工作区，但不再属于仓库或发布源码归档。

### 说明
- 桌面功能无变更；本版本基于 `main` 重新构建 macOS 发行包，并包含忽略 docs 的仓库整理。
- **macOS 环境要求**：Apple Silicon（arm64）、macOS 11.0 及以上；MSH 转换、CAD/`.geo` 网格生成与重新生成示例网格需外部 Gmsh CLI >= 4.0（`brew install gmsh`，或设置 `RUST_FEM_GMSH`）。
- **ad-hoc 签名**：v0.2.2 未做 Developer ID 签名与公证。首次打开请右键应用选择「打开」，或执行 `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`。
- **更新版产物**：`v0.2.2` macOS 发布资产 SHA-256 `fae9c359bd0bb52a6f406f435df7027e206cab6abd27f36fccde99e7470bbc53`（`CFBundleVersion=20261227.233602`）。
- 发布包附带 SHA-256 校验文件，可用 `shasum -a 256 -c <file>.sha256` 校验。

## 0.2.1 - 2026-12-27

### 新功能
- 新增可运行的 3D Hex8 悬臂梁示例（`examples/cantilever_3d/`）：4 m × 1 m × 1 m、12 × 4 × 4 结构化网格、`ThreeDimensional` 材料、左端面全约束、右端面向下载荷，附已提交 Gmsh 2.2 网格与 CLI 验证结果。
- 新增顶层 `examples/README.md` 案例索引。

### 文档
- 为 `cantilever_q4` 与 `cantilever_3d` 各新增中文逐步操作说明（`操作说明.md`），覆盖 GUI 流程（打开案例、Check Model、Solve、结果显示、节点探针/极值）、CLI 运行与预期报告、网格重新生成命令。
- 从各示例 README 与根 README 链接到操作说明。

### 说明
- **macOS 环境要求**：Apple Silicon（arm64）、macOS 11.0 及以上；MSH 转换、CAD/`.geo` 网格生成与重新生成示例网格需外部 Gmsh CLI >= 4.0（`brew install gmsh`，或设置 `RUST_FEM_GMSH`）。
- **ad-hoc 签名**：v0.2.1 未做 Developer ID 签名与公证。首次打开请右键应用选择「打开」，或执行 `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`。
- **更新版产物**：`v0.2.1` macOS 发布资产 SHA-256 `80b66c340aa9a5973e76dd38f6b759098bc7d7c8af6db64cef0bd95f8b46fd8a`（`CFBundleVersion=20261227.120928`）。
- 发布包附带 SHA-256 校验文件，可用 `shasum -a 256 -c <file>.sha256` 校验。

## 0.2.0 - 2026-12-27

### 新功能
- 边界条件与载荷编辑（Dirichlet、Surface Traction、Nodal Force、体力）：行内校验、非有限输入阻止保存、视口物理组/节点拾取绑定。
- Check Model 与后台 Solve（`Solving linear system…`、`Preparing result cache…` 阶段进度）、结构化诊断、模型修改后结果失效以及失败恢复。
- 结果后处理：位移幅值/Ux/Uy/Uz/节点 von Mises 云图、Deformed/Undeformed 变形显示、True/Auto/Custom 缩放、自动/手动色标范围、色标图例、完整 Analysis Report 摘要与拒绝损坏结果的完整性守卫。
- 节点探针与 Max/Min 极值定位：按当前显示位置拾取节点、显示 0-based 节点信息（坐标、位移分量/幅值、节点 von Mises、反力、当前字段值）、图例 Min/Max 点击定位及空白点击清除；过期/无结果状态下禁用。
- 大网格支持：后台网格指标/视图/BVH 准备与结果字段缓存（含阶段文本）、64 MiB GPU 缓冲分块与多次 `draw_indexed`、非阻塞 `Large mesh` 软警告，以及保留原场景的 GPU 超限/分配失败结构化诊断。
- 节点索引视口渲染（独立标量/位移缓冲与结果云图着色器）及 opt-in 10 万域单元 release 性能基准。

### 文档
- 补齐 `MIT OR Apache-2.0` 许可证元数据与版权占位说明。
- 扩充用户测试指南：边界条件/载荷编辑、Check Model/Solve、结果/节点探针流程与文件边界说明。
- 记录 macOS ad-hoc 打包验证、quarantine 处理、Public Release Gate 步骤与打包 `.app` 冒烟结果。

### 说明
- **macOS 环境要求**：Apple Silicon（arm64）、macOS 11.0 及以上；MSH 转换与 CAD/`.geo` 网格生成需用户自行安装 Gmsh CLI >= 4.0（`brew install gmsh`，或设置 `RUST_FEM_GMSH`）。
- **ad-hoc 签名**：v0.2.0 未做 Developer ID 签名与公证。首次打开请右键应用选择「打开」，或执行 `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`。
- **不在本版本范围**：非线性/接触求解、单元探针/坏单元高亮、GUI 自动写 VTU/JSON、Mac App Store、内置自动更新以及公开分发所需的 Developer ID 签名/公证。
- 发布包附带 SHA-256 校验文件，可用 `shasum -a 256 -c <file>.sha256` 校验。

## 0.1.0 - 2026-12-27

### 新功能
- 线性弹性 2D/3D 有限元求解器：Tri3、Quad4、Tet4、Hex8 单元，稀疏 Cholesky 求解、自由度消去 Dirichlet 约束、体力、面力与节点力。
- 支持 JSON `case.json` 输入及 JSON/VTU 结果输出（节点位移与 von Mises 应力）。
- 验证体系：刚体模态、分片测试、解析基准、MMS 收敛阶以及独立 Python 参考求解器交叉验证。
- macOS 桌面 Pre/Post Processor：Analysis Case 创建/打开、材料编辑与校验、后台任务，以及支持旋转/平移/缩放、物理组/节点拾取与高亮的 wgpu 3D 视口。
- 边界条件与载荷编辑（Dirichlet、Surface Traction、Nodal Force、体力）：行内校验、非有限输入阻止保存、视口物理组/节点拾取绑定。
- Check Model、后台 Solve（阶段进度与结构化诊断）、模型修改后结果失效以及失败恢复。
- 结果后处理：位移幅值/Ux/Uy/Uz/节点 von Mises 云图、Deformed/Undeformed 变形显示、True/Auto/Custom 缩放、自动/手动色标范围、图例、完整 Analysis Report 摘要，以及拒绝损坏结果的完整性守卫。
- 节点探针与 Max/Min 极值定位：按当前显示位置拾取节点、显示 0-based 节点信息（坐标、位移、von Mises、反力、当前字段值）、图例 Min/Max 点击定位及空白点击清除。
- 大网格支持：后台网格解析/视图/BVH 准备与结果字段缓存（含阶段文本）、64 MiB GPU 缓冲分块、非阻塞 `Large mesh` 软警告，以及保留原场景的 GPU 超限/分配失败结构化诊断。
- 通过外部 Gmsh CLI 导入 MSH 2.2 ASCII 网格，自动转换 4.x/二进制格式，支持取消、覆盖确认与原子落盘。
- 通过外部 Gmsh CLI 从 STEP/STP、BREP 和 `.geo` 生成网格：自动判定 2D Tri3 / 3D Tet4，可选全局 `MeshSizeMax`，自动创建 `curve_<tag>` / `surface_<tag>` 边界物理组与 `domain` 域组，拒绝 IGES/IGS，支持取消与原子落盘。
- 通过 `cargo-packager` 提供 macOS arm64 的 `rust-fem Pre-Post.app` 与 `.dmg`（ad-hoc 签名、最低 macOS 11.0、不捆绑 Gmsh），并附带发布门禁与 quarantine 文档。
- 项目许可证采用 `MIT OR Apache-2.0`。

### 修复
- 加固 CAD/GEO 网格生成：字面量物理组名、MSH 2.2 ASCII 与 `Mesh.SaveAll=0`、大实体 tag 的探测输出、UTF-8 路径校验以及 `.geo` 选项覆盖。
- 修复并行任务下临时文件/暂存文件名可能冲突的问题。

### 说明
- **v0.1.0 为预览版**：当前桌面端覆盖完整线性弹性预览工作流：Analysis Case 与网格导入/生成、材料与边界条件/载荷编辑、Check Model/后台 Solve、结果显示与节点探针/极值定位。非线性/接触求解、单元探针/坏单元高亮、GUI 自动写 VTU/JSON 以及公开分发所需的 Developer ID 签名/公证不在本版本范围内。
- **更新版产物**：发布资产已更新为完整桌面工作流构建（`CFBundleVersion=20261227.113646`，DMG SHA-256 `0d62e6860c250c6133566ef08a011a06d473eb5a5ce579ffc2583ac9df80b406`）。
- **macOS 环境要求**：Apple Silicon（arm64）、macOS 11.0 及以上；MSH 转换与 CAD/`.geo` 网格生成需用户自行安装 Gmsh CLI >= 4.0（`brew install gmsh`，或设置 `RUST_FEM_GMSH`）。
- **ad-hoc 签名**：v0.1.0 未做 Developer ID 签名与公证。首次打开请右键应用选择「打开」，或执行 `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`。
- 发布包附带 SHA-256 校验文件，可用 `shasum -a 256 -c <file>.sha256` 校验。
