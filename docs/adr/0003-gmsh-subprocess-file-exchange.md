# Gmsh 采用子进程 CLI + 文件交换集成

桌面端需要 Gmsh 的 CAD 导入与网格生成能力，但 Gmsh 采用 GPL-2.0-or-later 许可，且官方无 Rust API；现成 Rust 绑定均陈旧或与 5.0 版本错配；Homebrew `libgmsh` 依赖 40 个绝对路径 dylib（约 82.6 MB），FLTK 也无法嵌入其他 GUI 工具包。我们决定通过受控子进程调用 `gmsh` CLI 并以文件（CAD/`.geo`/`.msh` → 2.2 ASCII `.msh`）交换数据，不链接 `libgmsh`、不维护 FFI、不嵌入或启动 Gmsh GUI。这样在保持许可边界清晰的同时获得崩溃隔离、可 kill 取消与零 FFI 维护成本。

## Considered Options

- 进程内 C API/FFI 绑定：可共享内存网格、支持 `drawInCurrentContext` 绘图，但链接 Gmsh 构成 GPL combined work，且需自管 5.0 绑定与 macOS 打包。
- 嵌入/独立启动 Gmsh FLTK GUI：FLTK 无法嵌入其他 GUI 工具包窗口，独立 GUI 会割裂界面体验。
- 仅把路径交给用户自装 Gmsh：不满足集成目标，也无法控制物理组与输出格式。
