# 桌面 GUI 采用 eframe/egui + egui_wgpu 自定义 wgpu 视口

首版需要纯 Rust 单栈的本地桌面 CAE 前后处理器，具备自定义 3D 网格/结果渲染与交互测试能力。我们决定采用 `eframe`/`egui 0.38.1` + `egui_wgpu 0.38.1`，在 `egui_wgpu::CallbackTrait` 同一 RenderPass 内以自定义 wgpu 管线绘制 3D 视口，并使用 `rfd` 原生文件对话框与 `egui_kittest` 作为 UI 测试工具；首版接受窗口内 `MenuBar`，原生 macOS 系统菜单栏留待后续按需通过 `muda` 接入。相比 Tauri 的 JS/TS 双栈与旧系统 WebGL2、Slint 的 unstable wgpu 3D 集成、iced 的发布滞后与 Qt 的双语言/LGPL 义务，该栈维护活跃、MIT/Apache 许可宽松且测试能力明确。

## Considered Options

- Tauri 2 + vtk.js/Three.js：原生菜单/对话框/DMG 一等支持，但引入 JS/TS 双栈与 IPC 数据边界，且 macOS 26 以下 WKWebView 只能 WebGL 2。
- Slint + wgpu：原生菜单体验好，但 wgpu 3D 集成位于 unstable feature；Royalty-free 需署名或商业许可。
- iced：Elm 架构与测试干净，但发布节奏慢、依赖 wgpu ^27、无原生菜单。
- Qt 6 + cxx-qt + VTK：CAE 3D 组件成熟，但双语言工具链、Qt LGPL 义务、cxx-qt API 高频变动且 Qt 6.12 要求 macOS 14.4+。
