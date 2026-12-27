# GUI 作为独立 workspace crate，core 保持 GUI-free/Gmsh-free

桌面前端新增大量 GUI/渲染依赖，Gmsh 通过子进程集成；若把 GUI 代码或 egui/wgpu 依赖放进 `rust-fem` 根 crate，会让 core 求解器与 CLI 携带重型依赖并模糊边界。我们决定保持根 crate `rust-fem` 为 core 库 + CLI（不依赖 GUI/Gmsh），在 workspace 中新增 binary crate `crates/rust-fem-gui`；其内部按 `app`（唯一可变状态与命令）、`ui`（纯 egui 视图）、`viewport`（深模块：wgpu 资源/相机/拾取/高亮）、`gmsh`（深模块：Gmsh Adapter）、`jobs`（后台线程 + 通道）和 `project_io`（case.json 与 2.2 mesh IO）划分，避免视图直接触达 Gmsh、求解器与文件 IO。

## Considered Options

- 在根 crate 增加 GUI binary（`src/bin` 或同 crate）：代码更少，但 GUI 依赖污染 core/CLI，且 core 会暴露非领域依赖。
- 现在就拆 `rust-fem-core` + `rust-fem-gui` 两 crate 并移动现有源码：边界更清晰，但引入无收益的迁移成本；首版保留根 crate 作为 core，后续需要时再拆。
- 扁平单 crate 的 GUI 模块：简单但难以强制 `ui`/`viewport`/`gmsh` 的依赖边界。

## 修订：mesh_import 与 mesh_metrics（2026-12-27）

实现 `.msh` 导入后，模块划分补充两个模块：`mesh_import`（编排 `.msh` 格式探测、Gmsh 临时转换、结构检查、覆盖确认后的原子持久化；2.2 读取委托 `project_io`）与 `mesh_metrics`（纯 Mesh 摘要度量：bbox 对角线与最大单元尺寸）。`gmsh` 仍只负责外部 CLI adapter，`jobs` 保持通用后台执行/进度/取消，`ui` 仍只调用 `app` 与 `viewport`，不直接触达 Gmsh 或文件 IO；本修订不改变 `ui`/`viewport`/`gmsh` 的核心边界。
