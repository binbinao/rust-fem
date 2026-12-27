# 19: 通过 Gmsh 导入 `.msh` 并持久化到项目

**What to build:** 用户可从 GUI 导入已有 `.msh`：2.2 ASCII 直接读取，4.x/二进制自动经外部 `gmsh` CLI 转换为 2.2 后读取；成功后把 2.2 `.msh` 保存到项目目录并原子替换当前 Mesh，失败/取消保留旧 Mesh；缺少或版本过低的 Gmsh 给出安装引导。导入只做解析与结构检查，不自动执行完整校验。

**Blocked by:**
- 17 — GUI 工作区、Classic CAE 外壳与 Analysis Case 打开/保存/Material 编辑
- 18 — Classic CAE 3D 视口：网格渲染、相机与拾取基础

**Status:** ready-for-agent

验收标准：

- [ ] Gmsh Adapter 以子进程 CLI + 文件交换实现发现与版本探测：`RUST_FEM_GMSH` → `PATH` 中 `gmsh` → Homebrew 路径；`gmsh --version` 要求 >= 4.0；不链接 libgmsh、不做 FFI、不嵌入 FLTK。
- [ ] Import `.msh` 流程：2.2 ASCII 直接解析；4.x/二进制经 `gmsh <in> -format msh22 -o <out> -save` 转为临时 2.2 后解析；转换保留物理组；高阶/wedge/pyramid 等不支持类型返回明确错误。
- [ ] 2.2 `.msh` 复制/保存到项目目录（目标已存在时询问覆盖），`mesh_path` 更新为相对项目目录路径；输出先写临时位置，解析/结构检查成功后才原子替换项目目标与当前 Mesh；失败/取消保持原项目与旧 Mesh。
- [ ] 导入在后台 `jobs` 任务中执行：显示不确定进度与日志；错误结构化（`GmshNotFound`/`GmshUnsupportedVersion`/`GmshSpawnFailed`/`GmshNonZeroExit { stage, exit_code, log_tail }`/`MeshParse`/`Cancelled`/I/O）并展示阶段、退出码与 stderr 摘要；缺失时给出 `brew install gmsh` 或设置 `RUST_FEM_GMSH` 的引导。
- [ ] 导入成功后树/Inspector 显示 Mesh 摘要与物理组（`(dimension, tag, name)`）、bbox 对角线与最大单元尺寸读数，并记录 info 日志（如 “Mesh loaded: N nodes / M elements — run Check Model”）；不自动执行完整 `validate`。
- [ ] 测试：fake Gmsh CLI 脚本覆盖发现、版本过低、非零退出、转换成功/失败、解析错误与取消；真实 Gmsh 端到端用 `#[ignore]`/feature/环境显式开启（默认不跑）；`egui_kittest` 覆盖导入后的 UI 状态与错误保持原网格；默认 `cargo test --workspace` 不依赖 Gmsh/GPU。
