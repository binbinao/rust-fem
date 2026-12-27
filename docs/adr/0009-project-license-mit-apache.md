# 项目采用 MIT OR Apache-2.0 双许可

`rust-fem` 仓库当前没有 LICENSE 文件，`Cargo.toml` 也没有 `license` 字段，属于未声明许可状态；而桌面端依赖（`egui`/`eframe`/`wgpu`、`rfd`、`cargo-packager` 等）均为 MIT/Apache-2.0 宽松许可，Gmsh 通过子进程边界使用。我们决定在首次分发前将项目许可证定为 **`MIT OR Apache-2.0`** 双许可：根目录添加 `LICENSE-MIT` 与 `LICENSE-APACHE`，根 crate 与未来 workspace 成员在 `Cargo.toml` 中统一补 `license = "MIT OR Apache-2.0"`；版权行暂用 `Copyright (c) 2026 rust-fem contributors`（公开前如有确定的个人或组织名称可替换）。不选择 GPL 许可，以保留未来分发与商业/闭源兼容的灵活性；LICENSE 文件由后续实现阶段补齐，并列入首次分发前检查项。

## Considered Options

- 仅 MIT：更简单，但缺少 Apache-2.0 的明确专利授权条款。
- 仅 Apache-2.0：专利条款完整，但与部分依赖/用户偏好的 MIT 兼容性面略窄。
- GPL-2.0-or-later：与 Gmsh 许可兼容，但会约束整个项目与未来闭源/商业分发路径，而 Gmsh 已由子进程隔离。
- 暂不声明许可：当前默认保留所有权利，无法合规公开分发，故在首次分发前必须补齐。
