# Rust 桌面 GUI 与 3D 视口技术栈调研

Type: research
Status: resolved

## Question

对照一手来源对比面向 macOS 本地桌面 CAE 前/后处理器的候选技术栈与 3D 视口方案，为 GUI 架构定案提供事实依据：

- 原生 Rust GUI 路线：`egui`/`eframe`、Slint、iced 等（成熟度、维护活跃度、原生菜单/文件对话框、3D 视口集成、状态管理/测试能力、macOS 打包）。
- Web 前端路线：Tauri + Web 前端（Three.js/vtk.js 等）与纯桌面原生的取舍。
- Qt/C++ 桥接路线（如 cxx-qt 等）。
- 3D 网格渲染与拾取：基于 wgpu 的视口方案、大网格性能、着色器/材质定制、相机交互、拾取/高亮能力。
- 各候选栈的许可证兼容性（与开源分发及 Gmsh 集成方式的兼容性）与社区/文档成熟度。

产出：带来源引用的调研 Markdown，给出候选排序及需要用 prototype 验证的风险点。

## Answer

Findings 保存在一次性分支 `research/gui-stack` 的 `docs/research/gui-stack.md`（本地分支，仓库无 remote；查看：`git show research/gui-stack:docs/research/gui-stack.md`）。

关键结论：
- 首选方向：`eframe`/`egui 0.38.1` + `egui_wgpu 0.38.1` 自定义 wgpu 3D 视口（纯 Rust 单栈，MIT OR Apache-2.0，活跃维护，自带 `egui_kittest` 交互与 wgpu 截图测试）；缺口是无原生 macOS 系统菜单栏（issue #3411 open，可先用窗口内 `MenuBar` 或接 `muda`）、文件对话框用 `rfd`、打包用 `cargo-packager` 或自定义 `.app` 脚本；`egui-wgpu` 依赖 `wgpu ^30`，自研渲染器需对齐主版本。
- 次选：Tauri 2 + Web 前端（`vtk.js 38` 优先或 `Three.js 0.188`）；原生菜单/对话框/DMG/签名公证为一等支持，但 WKWebView WebGPU 需 macOS 26+、旧系统回退 WebGL2，且引入 JS/TS 双栈。
- 其他候选：Slint（wgpu 3D 集成处于 unstable、三许可含 GPLv3/署名/商业）、iced（发布节奏慢、无原生菜单）、Qt6 + cxx-qt + VTK（原生成熟但双语言 + Qt LGPL 义务 + cxx-qt API 频繁变动 + macOS 14.4+）。
- 3D 视口：wgpu 无内置拾取，可选 CPU BVH 射线（`parry3d-f64`）或 GPU ID-buffer；默认 buffer limits 需按大网格评估拆分；仓库已用 `nalgebra 0.35`/`f64` 可复用相机矩阵；WGSL 自定义 pipeline/colormap。
- 许可：候选均为宽松许可（MIT/Apache/BSD）；Gmsh GPL-2.0-or-later 非通用专有链接豁免，建议子进程调用；仓库当前未声明 license，分发前需补齐。
