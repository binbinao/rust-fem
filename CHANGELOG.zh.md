# 更新日志

`rust-fem` 的主要变更记录在此文件中。

## 0.1.0 - 2026-12-27

### 新功能
- 线性弹性 2D/3D 有限元求解器：Tri3、Quad4、Tet4、Hex8 单元，稀疏 Cholesky 求解、自由度消去 Dirichlet 约束、体力、面力与节点力。
- 支持 JSON `case.json` 输入及 JSON/VTU 结果输出（节点位移与 von Mises 应力）。
- 验证体系：刚体模态、分片测试、解析基准、MMS 收敛阶以及独立 Python 参考求解器交叉验证。
- macOS 桌面 Pre/Post Processor：Analysis Case 创建/打开、材料编辑与校验、后台任务，以及支持旋转/平移/缩放、物理组拾取和节点拾取高亮的 wgpu 3D 视口。
- 通过外部 Gmsh CLI 导入 MSH 2.2 ASCII 网格，自动转换 4.x/二进制格式，支持取消、覆盖确认与原子落盘。
- 通过外部 Gmsh CLI 从 STEP/STP、BREP 和 `.geo` 生成网格：自动判定 2D Tri3 / 3D Tet4，可选全局 `MeshSizeMax`，自动创建 `curve_<tag>` / `surface_<tag>` 边界物理组与 `domain` 域组，拒绝 IGES/IGS，支持取消与原子落盘。
- 通过 `cargo-packager` 提供 macOS arm64 的 `rust-fem Pre-Post.app` 与 `.dmg`（ad-hoc 签名、最低 macOS 11.0、不捆绑 Gmsh）。
- 项目许可证采用 `MIT OR Apache-2.0`。

### 修复
- 加固 CAD/GEO 网格生成：字面量物理组名、MSH 2.2 ASCII 与 `Mesh.SaveAll=0`、大实体 tag 的探测输出、UTF-8 路径校验以及 `.geo` 选项覆盖。
- 修复并行任务下临时文件/暂存文件名可能冲突的问题。

### 说明
- **v0.1.0 为预览版**：当前桌面端覆盖应用外壳、Analysis Case/材料编辑、视口交互以及网格导入/生成；GUI 的边界条件/载荷编辑、Check Model/Solve、结果显示与节点探针/极值定位将在后续版本提供。
- **macOS 环境要求**：Apple Silicon（arm64）、macOS 11.0 及以上；MSH 转换与 CAD/`.geo` 网格生成需用户自行安装 Gmsh CLI >= 4.0（`brew install gmsh`，或设置 `RUST_FEM_GMSH`）。
- **ad-hoc 签名**：v0.1.0 未做 Developer ID 签名与公证。首次打开请右键应用选择「打开」，或执行 `xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"`。
- 发布包附带 SHA-256 校验文件，可用 `shasum -a 256 -c <file>.sha256` 校验。
