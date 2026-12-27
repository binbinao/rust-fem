# 20: 从 CAD / `.geo` 生成 Mesh（两阶段 Gmsh、物理组与取消）

**What to build:** 用户可以从 STEP/STP、BREP 或 `.geo` 触发 Generate Mesh，指定可选全局最大单元尺寸，应用经外部 Gmsh CLI 生成 2D Tri3 或 3D Tet4 网格、自动创建边界与域物理组、把 2.2 `.msh` 落盘到项目目录并替换当前 Mesh；任务在后台运行、可取消并保留现有网格。

**Blocked by:** 19 — 通过 Gmsh 导入 `.msh` 并持久化到项目

**Status:** ready-for-agent

验收标准：

- [ ] 支持 STEP/STP、BREP（OCC 导入）与 `.geo` 输入；明确移除/拒绝 IGES/IGS（报不支持并说明 surface-only 限制）。
- [ ] 自动判定维度：含体积实体生成 3D Tet4；仅面实体生成 2D Tri3；仅支持一阶生成（不做二阶或 recombine）。
- [ ] `MeshSizeMax` 留空使用 Gmsh auto；填写仅接受有限且 > 0 的值，并在 UI 显示当前值/校验错误；只暴露全局最大单元尺寸，不提供尺寸场编辑器。
- [ ] 两阶段 CAD 流程：`gmsh -0` 探测 `.geo` 维度/实体 tags（`Printf` 协议）→ 生成含字面量物理组名的 `.geo` → `gmsh -2`/`-3` 生成；不把动态字符串作为 `Physical` 名称参数。
- [ ] 输出 MSH 2.2 ASCII：`Mesh.MshFileVersion=2.2`、`Mesh.Binary=0`、`Mesh.SaveAll=0`，并显式创建域物理组（`Physical Volume("domain")` / `Physical Surface("domain")`）；不允许 `SaveAll=1` 破坏 physical tag。
- [ ] 自动为每个边界实体创建 `curve_<tag>`（2D）或 `surface_<tag>`（3D）物理组；不为点/更低维实体建组；每个实体至多属于一个物理组；`.geo` 脚本自带的物理组透传。
- [ ] 生成在后台 `jobs` 中执行：显示不确定进度与流式 Gmsh 日志；支持取消（kill 子进程、清理临时文件、返回 `Cancelled`）；输出先写临时位置，成功后再原子替换项目 `.msh` 与当前 Mesh；失败/取消保持原网格并显示结构化诊断。
- [ ] 测试：fake Gmsh 脚本覆盖两阶段协议/失败/取消；真实 Gmsh 端到端测试用 `#[ignore]`/feature/环境显式开启并验证 2D/3D 生成与物理组；`egui_kittest` 覆盖 Generation 对 AppState/Mesh 的更新与错误恢复；默认测试不依赖 Gmsh/GPU。
