# 首版以 Gmsh 2.2 ASCII 作为唯一网格格式

现有 `rust-fem` 已有经过测试的 Gmsh 2.2 ASCII parser，而 Gmsh 5.0 默认写 MSH 4.2，且 4.2 解析（`$Entities`、实体→物理组映射、新计数格式）尚无现成可靠 Rust 库（`mshio` 仅支持 4.1 且只读）。我们决定首版保持 2.2 ASCII 为唯一 mesh 输入格式：适配器生成网格时强制 `Mesh.MshFileVersion=2.2`、`Mesh.Binary=0`、`Mesh.SaveAll=0`，并显式创建域物理组（`Physical Volume("domain")` / `Physical Surface("domain")`）；导入 4.x/二进制 `.msh` 时经 Gmsh CLI 自动转为临时 2.2 ASCII 后解析。这样不扩展现有 parser 范围，同时仍能接收 Gmsh 默认输出。

## 修订：原型验证（2026-12-27）

原型（`prototype/gmsh-pipeline`，ticket 09）实测 Gmsh 5.0.0-git：`Mesh.SaveAll=1` 虽然写出 `$PhysicalNames`，但所有元素 physical tag 为 `0`，导致 `boundary_cells` 绑定全部失效；改用 `SaveAll=0` + 显式 `domain` 物理组后，MSH 2.2 输出保留正确 physical tags，2D/3D STEP/BREP 生成网格均能解析并绑定求解。

## Considered Options

- 升级手写 parser 支持 MSH 4.1/4.2 或引入 `mshio`：可直接消费 Gmsh 5 默认输出，但 4.2 需自研 `$Entities` 映射，`mshio` 只读且仅覆盖 4.1。
- 仅接受 2.2 ASCII 并要求用户手动转换：实现最少，但用户从 Gmsh 5 默认导出 4.2 时会直接失败。
