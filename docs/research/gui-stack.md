# Rust 桌面 GUI 与 3D 视口技术栈调研（macOS 本地 CAE 前/后处理器）

- **日期 / 数据快照：** 2026-12-27（所有版本号、star、下载量均为该日从一手来源读取）
- **范围：** macOS 本地桌面端有限元前/后处理器（网格显示与拾取、结果云图、Gmsh 集成），为 GUI 架构选型提供事实依据
- **方法：** 仅采用一手来源（官方文档、官方仓库源码/README/CHANGELOG、crates.io / npm registry 元数据、SPDX 许可证文本、浏览器引擎官方博客）；每条结论后附来源链接。无法由一手来源直接证明的工程推断均显式标注 **[INFERENCE]**

## 0. 与当前仓库相关的既有事实（本地上下文）

- 求解器为纯 Rust（`edition = "2024"`），数值使用 `f64`；现有依赖 `nalgebra 0.35`、`faer 0.24.4`、`serde/serde_json`、`thiserror`；尚未声明 crate license（`Cargo.toml` 无 `license` 字段，仓库根目录无 `LICENSE*` 文件）。
- 已有自研 Gmsh 2.2 ASCII `.msh` 解析器（含 `$PhysicalNames`），输入为 `case.json`，输出 JSON 与 `.vtu`（ParaView 兼容，含位移与节点 von Mises 应力）。
- 前/后处理器的最低功能面：打开 `.msh` / `case.json`、三维网格视口（旋转/平移/缩放）、按物理组选择边界与载荷、结果云图与色标、单元/节点拾取与高亮、原生文件对话框与菜单、macOS `.app`/`.dmg` 打包。

---

## 1. 结论摘要

**首选（推荐定案方向）：`eframe`/`egui` + `egui_wgpu` 自定义 wgpu 3D 视口。**

- 纯 Rust 单栈；`eframe` 默认使用 `wgpu` 渲染（macOS 上走 Metal），可通过 `egui_wgpu::CallbackTrait` / `egui_wgpu::Callback::new_paint_callback` 在 egui 的同一渲染通道内绘制自定义 3D，或渲染到纹理后 `register_native_texture` 显示。
- 维护活跃度最高一档：0.38.1（2026-12-15），近半年约每 1–2 个月发布一次；33,073 stars；`egui` 累计下载 39.15M、`eframe` 30.90M。
- 测试能力明确：官方 `egui_kittest`（0.38.1）提供 `Harness`、基于 AccessKit 的按标签查询/点击，以及 wgpu 截图快照测试。
- 许可证为 `MIT OR Apache-2.0`，与开源分发及 Gmsh（GPL）边界无冲突（详见第 6 节）。
- 主要缺口：无原生 macOS 系统菜单栏（issue #3411 仍 open），需先用窗口内 `MenuBar` 或后续接 `muda`；无内置文件对话框，使用 `rfd`；无内置打包器，使用 `cargo-packager` 或自定义 `.app` 脚本。

**次选（强力替代，值得做并行原型）：Tauri 2 + Web 前端（`vtk.js` 优先，`Three.js` 备选）。**

- macOS 原生菜单、原生对话框、DMG/`.app`/universal binary、签名与公证均为官方一等支持；系统 `WKWebView` 不打包运行时，包体显著更小。
- `vtk.js` 自带 CAE 所需管线组件（`PolyDataMapper`、`ColorTransferFunction`、`ScalarBarActor`、`CellPicker`/`PointPicker`，且已存在 WebGPU 版 `PolyDataMapper`/`ScalarBarActor` 模块）；`Three.js` 的 `WebGPURenderer` 自动回退 WebGL 2，`Raycaster` 可做拾取。
- 主要风险：WKWebView 的 WebGPU 仅在 macOS 26（Safari 26.0）起默认可用，旧系统只能回退 WebGL 2（Safari 15 起支持且基于 Metal）；引入 JS/TS 与 Rust 双栈及 IPC 数据边界；Tauri 3 仍在 alpha。

**其余候选：** Slint（原生菜单体验最好，但 wgpu 3D 集成处于 `unstable-wgpu-30` 实验特性、三许可证需注意署名义务）；iced（架构与 `iced_test` 干净，但发布节奏明显放慢、无原生菜单栏）；Qt 6 + `cxx-qt` + VTK（CAE 3D 最“现成”，但双语言工具链 + Qt LGPL 义务 + `cxx-qt` API 频繁变动 + Qt 6.12 要求 macOS 14.4+）。

---

## 2. 候选栈逐一分析

### 2.1 `egui` / `eframe`（原生 Rust，immediate-mode）

| 维度 | 事实 | 来源 |
|---|---|---|
| 版本与活跃度 | `egui` 0.38.1（2026-12-15）；近版本 0.38.0（2026-12-01）、0.37.0（2026-10-15）、0.36.2（2026-09-08）；仓库 33,073 stars，最近推送 2026-12-18；`egui` 下载 39,153,439，`eframe` 30,902,676 | [crates.io egui](https://crates.io/crates/egui)、[GitHub emilk/egui](https://github.com/emilk/egui)、[Releases](https://github.com/emilk/egui/releases) |
| 许可证 | `MIT OR Apache-2.0`（GitHub 探测器显示 Apache-2.0，crates.io 元数据为双许可） | [crates.io egui](https://crates.io/crates/egui)、[GitHub API](https://api.github.com/repos/emilk/egui) |
| 渲染后端 | `eframe` 默认使用 `wgpu`（可选用 `glow`，通过 `glow` feature + `NativeOptions::renderer = Renderer::Glow`）；原生窗口基于 `egui-winit` | [eframe README](https://github.com/emilk/egui/blob/main/crates/eframe/README.md) |
| 3D 视口集成 | 三种官方路径：① `egui_wgpu` 自定义绘制回调（`egui_wgpu::Callback::new_paint_callback(rect, ...)`，实现 `CallbackTrait::paint`，在同一 wgpu `RenderPass` 中绘制）；② 渲染到纹理，`Renderer::register_native_texture` 注册为 `egui::TextureId` 后 `ui.image` 显示；③ 3D 引擎铺在 egui 之下（`bevy_egui` / `three-d`）。官方示例：`custom3d_wgpu.rs` | [egui_wgpu CallbackTrait](https://docs.rs/egui-wgpu/latest/egui_wgpu/trait.CallbackTrait.html)、[renderer.rs](https://github.com/emilk/egui/blob/main/crates/egui-wgpu/src/renderer.rs)、[custom3d_wgpu.rs](https://github.com/emilk/egui/blob/main/crates/egui_demo_app/src/apps/custom3d_wgpu.rs)、[README FAQ](https://github.com/emilk/egui/blob/main/README.md) |
| 0.38 新增 | `egui::EmbeddedView`：支持将原生/OS 控件嵌入 egui 表面（`EmbeddedViewPlacement::Below/Above`），便于后续嵌入系统原生视图 | [egui CHANGELOG 0.38.0](https://github.com/emilk/egui/blob/main/CHANGELOG.md) |
| 原生菜单 | **无**系统级菜单栏 API；`egui::containers::menu::MenuBar` 是窗口内水平菜单栏。原生 macOS 菜单栏请求 issue #3411（2023-09-28 创建）截至快照仍 open。可用第三方 `muda`（AppKit 后端在 macOS 默认启用，Apache-2.0 OR MIT）自行接入 | [docs.rs MenuBar](https://docs.rs/egui/0.38.1/egui/containers/menu/index.html)、[issue #3411](https://github.com/emilk/egui/issues/3411)、[muda README](https://github.com/tauri-apps/muda)、[crates.io muda](https://crates.io/crates/muda) |
| 文件对话框 | 非内置；官方示例与 FAQ 使用 `rfd`（`rfd::FileDialog::new().pick_file()`，MIT，0.18.0，2026-11-07） | [file_dialog 示例](https://github.com/emilk/egui/blob/main/examples/file_dialog/src/main.rs)、[README FAQ](https://github.com/emilk/egui/blob/main/README.md)、[crates.io rfd](https://crates.io/crates/rfd) |
| 状态管理 | immediate-mode：状态由应用自身结构体持有；官方 demo 以 serde 可序列化 `State` + `eframe::get_value/set_value` + `App::save` 实现持久化，用 `ctx.memory_mut(|m| *m = Default::default())` 重置 | [wrap_app.rs](https://github.com/emilk/egui/blob/main/crates/egui_demo_app/src/wrap_app.rs)、[egui README](https://github.com/emilk/egui/blob/main/README.md) |
| 测试 | `egui_kittest` 0.38.1（MIT/Apache）：`Harness::new_ui/new_ui_state`、AccessKit 角色/标签查询与点击、可访问性自动检查、`wgpu`+`snapshot` feature 截图快照测试 | [egui_kittest README](https://github.com/emilk/egui/blob/main/crates/egui_kittest/README.md)、[crates.io](https://crates.io/crates/egui_kittest) |
| macOS 打包 | eframe 本身不含打包器；`cargo-packager`（Apache-2.0 OR MIT，0.11.8）README 明确列出 egui 示例，macOS 输出 `.dmg` 与 `.app` | [cargo-packager README](https://github.com/crabnebula-dev/cargo-packager)、[crates.io](https://crates.io/crates/cargo-packager) |
| wgpu 版本耦合 | `egui-wgpu 0.38.1` / `eframe 0.38.1` 依赖 `wgpu ^30.0`（wgpu 最新 31.0.1），自研渲染器需与 egui 所用 wgpu 主版本对齐 | [crates.io egui-wgpu deps](https://crates.io/api/v1/crates/egui-wgpu/0.38.1/dependencies)、[crates.io wgpu](https://crates.io/crates/wgpu) |

### 2.2 `iced`（原生 Rust，Elm 架构）

| 维度 | 事实 | 来源 |
|---|---|---|
| 版本与活跃度 | 最新发布 `iced 0.14.0`（2025-12-07，距快照约一年）；master 版本为 `0.15.0-dev`；自 0.14.0 发布后 master 已有约 781 次提交（GitHub commits API，`since=2025-12-08`）；仓库 32,391 stars，最近推送 2026-12-23；`iced` 下载 4.11M | [crates.io iced](https://crates.io/crates/iced)、[GitHub releases](https://github.com/iced-rs/iced/releases)、[crates.io iced versions](https://crates.io/api/v1/crates/iced/versions)、[master Cargo.toml](https://github.com/iced-rs/iced/blob/master/Cargo.toml) |
| 许可证 | `MIT` | [crates.io iced](https://crates.io/crates/iced) |
| 渲染后端 | 默认 feature 启用 `wgpu`；README（0.14.0 标签）说明内建 `iced_wgpu`（Vulkan/Metal/DX12）与 `iced_tiny_skia` 软件渲染回退；README 同时标注 “Iced is currently experimental software” | [iced 0.14.0 README](https://github.com/iced-rs/iced/blob/0.14.0/README.md)、[master Cargo.toml](https://github.com/iced-rs/iced/blob/master/Cargo.toml) |
| 3D 视口集成 | `iced::widget::shader`：实现 `shader::Program`，`Primitive::prepare`（device/queue 上传 uniform/几何）与 `render`（`CommandEncoder` 绘制）或 `draw`（复用 RenderPass）；官方 `custom_shader` 示例展示 3D 立方体渲染 | [docs.rs shader](https://docs.rs/iced/0.14.0/iced/widget/shader/index.html)、[custom_shader scene.rs](https://github.com/iced-rs/iced/blob/master/examples/custom_shader/src/scene.rs)、[primitive.rs](https://github.com/iced-rs/iced/blob/master/wgpu/src/primitive.rs) |
| 原生菜单 | 未发现原生菜单栏 API：0.14.0 模块列表无 `menu` 模块，仓库中 `menu.rs` 仅为 `widget/src/overlay/menu.rs`（pick_list/combo_box 的下拉菜单内部实现） | [docs.rs iced 0.14.0](https://docs.rs/iced/0.14.0/iced/)、[iced 仓库树](https://github.com/iced-rs/iced) |
| 文件对话框 | 非内置；官方 `editor` 示例使用 `rfd::AsyncFileDialog`（rfd 为 workspace 依赖） | [editor example](https://github.com/iced-rs/iced/blob/master/examples/editor/src/main.rs)、[master Cargo.toml](https://github.com/iced-rs/iced/blob/master/Cargo.toml) |
| 状态管理 | Elm 架构：State / Messages / View / Update（0.14.0 README）；`iced::application(new, update, view)` 组织 | [iced 0.14.0 README](https://github.com/iced-rs/iced/blob/0.14.0/README.md) |
| 测试 | `iced_test 0.14.0`（MIT）：headless `Simulator`，可用 `ICED_TEST_BACKEND` 选后端，支持截图 `Snapshot` 与 `matches_image`/`matches_hash` 断言 | [test/src/simulator.rs](https://github.com/iced-rs/iced/blob/master/test/src/simulator.rs)、[crates.io iced_test](https://crates.io/crates/iced_test) |
| macOS 打包 | 无官方自带打包器文档；`cargo-packager` 为通用可执行文件打包器（README 未列 iced 示例）**[INFERENCE]** 可用于任意二进制生成 `.app`/`.dmg` | [cargo-packager README](https://github.com/crabnebula-dev/cargo-packager) |
| wgpu 版本耦合 | `iced_wgpu 0.14.0` 依赖 `wgpu ^27.0`，与当前 wgpu 31.0.1 相差 4 个大版本（master 已使用 wgpu 30） | [crates.io iced_wgpu deps](https://crates.io/api/v1/crates/iced_wgpu/0.14.0/dependencies)、[master Cargo.toml](https://github.com/iced-rs/iced/blob/master/Cargo.toml) |

### 2.3 `Slint`（原生 Rust，声明式 `.slint`）

| 维度 | 事实 | 来源 |
|---|---|---|
| 版本与活跃度 | `slint 1.19.1`（2026-11-24）；1.19.0（11-16）、1.18.1（09-21）、1.17.1（07-07），发布节奏约 1–2 个月；仓库 25,144 stars，最近推送 2026-12-26；下载 3.70M | [crates.io slint](https://crates.io/crates/slint)、[GitHub releases](https://github.com/slint-ui/slint/releases)、[GitHub API](https://api.github.com/repos/slint-ui/slint) |
| 许可证 | 三选一：GPLv3；Slint Royalty-free 2.0（免费用于专有桌面/移动/Web 应用，但需披露使用 Slint，如 `AboutSlint` 控件或徽章，否则需商业许可；嵌入式不含）；商业许可。crates.io 元数据：`GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0` | [LICENSE.md](https://github.com/slint-ui/slint/blob/master/LICENSE.md)、[crates.io slint](https://crates.io/crates/slint)、[slint.dev/pricing](https://slint.dev/pricing) |
| 渲染后端 | 默认 Winit 后端 + FemtoVG（OpenGL）；可选 Skia、`renderer-femtovg-wgpu`（Metal/Vulkan/D3D）、software、Qt 后端；Winit 后端支持 macOS | [Backends & Renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/)、[Winit backend](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backend_winit/) |
| 3D 视口集成 | 提供 `slint::wgpu_30` 模块：`BackendSelector::require_wgpu_30`、`Window::set_rendering_notifier()`（underlay/overlay 渲染回调，提供同一 device/queue）、`slint::Image::try_from<wgpu::Texture>()`。**注意：该模块位于 `unstable-wgpu-30` feature 之后，官方文档注明“may be removed or changed in future minor releases”**；另有 `renderer-femtovg-wgpu` 与 `SkiaWGPU30Renderer` | [Slint wgpu_30 文档](https://docs.slint.dev/latest/docs/rust/slint/wgpu_30/)、[BackendSelector](https://docs.slint.dev/latest/docs/rust/slint/struct.BackendSelector) |
| 原生菜单 | `.slint` 声明式 `MenuBar`/`Menu`/`MenuItem`；官方文档说明“菜单栏可能为原生或由 Slint 渲染，取决于平台”；macOS 上首菜单为应用菜单，支持 `MenuItemRole`（preferences/hide/quit 等）自动移入应用菜单；Qt 后端下由 Slint 在窗口内渲染 | [Slint Window/MenuBar 参考](https://docs.slint.dev/latest/docs/slint/reference/window/window/) |
| 文件对话框 | `slint 1.19.1` 的 crates.io 依赖列表不含 rfd 或文件对话框 crate；公开文档中未发现内置原生文件对话框 API；Slint 仓库 `Cargo.lock` 中解析了 `rfd`（工具/示例生态常用做法） | [slint deps](https://crates.io/api/v1/crates/slint/1.19.1/dependencies)、[Slint Cargo.lock](https://github.com/slint-ui/slint/blob/master/Cargo.lock)、[crates.io rfd](https://crates.io/crates/rfd) |
| 状态管理 | 声明式属性/回调；`Window`/`Dialog` 组件映射为 Rust 结构体（`include_modules!`/`slint!` 宏生成），可在 Rust 侧读写属性、注册回调 | [docs.rs slint 文档摘要](https://docs.rs/slint/latest/slint/)、[Slint README](https://github.com/slint-ui/slint/blob/master/README.md) |
| 测试 | `i-slint-backend-testing` 1.19.1 提供“preliminary API for UI testing… run headless in CI”，但文档明确注明“This library is an internal crate of the Slint project” | [docs.rs i-slint-backend-testing](https://docs.rs/i-slint-backend-testing/latest/i_slint_backend_testing/)、[crates.io](https://crates.io/crates/i-slint-backend-testing) |
| macOS 打包 | 官方 macOS 打包指南：XcodeGen `project.yml` + Cargo 构建脚本 + Info.plist/图标；另有 `cargo-packager` 的 slint 示例 | [Slint macOS Packaging](https://docs.slint.dev/latest/docs/slint/guide/platforms/desktop/packaging/macos/)、[cargo-packager README](https://github.com/crabnebula-dev/cargo-packager) |
| wgpu 版本耦合 | 1.19.1 同时依赖 `wgpu ^30` 与 `^29.0.4`（不同 feature），当前最新 31.0.1 | [crates.io slint deps](https://crates.io/api/v1/crates/slint/1.19.1/dependencies) |

### 2.4 Tauri 2 + Web 前端（`Three.js` / `vtk.js`）

| 维度 | 事实 | 来源 |
|---|---|---|
| 版本与活跃度 | 稳定线 `tauri 2.13.1`（2026-12-12）；`3.0.0-alpha.7`（2026-12-13）；仓库 114,259 stars，最近推送 2026-12-26；下载 59.47M | [crates.io tauri versions](https://crates.io/api/v1/crates/tauri/versions)、[GitHub API](https://api.github.com/repos/tauri-apps/tauri) |
| 许可证 | `Apache-2.0 OR MIT`（仓库探测器 Apache-2.0） | [crates.io tauri](https://crates.io/crates/tauri)、[GitHub API](https://api.github.com/repos/tauri-apps/tauri) |
| 架构 | Core 进程 + 系统 WebView 进程；WebView **不打包**进可执行文件，运行时动态链接，官方称“使应用显著更小”，但“需要像传统 Web 开发一样处理平台差异”；macOS 使用 `WKWebView`；开发前提为 macOS Catalina (10.15)+ | [Process Model](https://v2.tauri.app/concept/process-model/)、[Webview Versions](https://v2.tauri.app/reference/webview-versions/)、[Prerequisites](https://v2.tauri.app/start/prerequisites/) |
| 原生菜单 | 一等支持：Rust `MenuBuilder`/`Menu` + `app.set_menu(...)`；JS `Menu.new` + `setAsAppMenu()`。官方注明 macOS 上顶层项必须为 SubMenu | [Window Menu 指南](https://v2.tauri.app/learn/window-menu/) |
| 文件对话框 | 官方插件 `tauri-plugin-dialog`（稳定线 2.9.0，2026-11-30，Apache-2.0 OR MIT）：`app.dialog().file()...blocking_pick_file()/blocking_save_file()` 等原生对话框 | [Dialog 插件文档](https://v2.tauri.app/plugin/dialog/)、[crates.io 版本](https://crates.io/api/v1/crates/tauri-plugin-dialog/versions) |
| 状态管理 | Rust 侧 `app.state::<T>()` 管理共享状态，需 `Mutex` 等内部可变性；前端框架自选 | [State Management](https://v2.tauri.app/develop/state-management/) |
| IPC 与大网格数据 | v2 IPC 基于自定义协议重写，支持 Raw Requests / Raw Payloads（此前全 JSON 序列化，超过几 KB 后开销明显）；Rust 可用 `tauri::ipc::Response::new(Vec<u8>)` 直接返回 ArrayBuffer 避免 JSON 开销；官方建议直接读文件进 WebView 时用 `convertFileSrc` | [Calling Rust from the Frontend](https://v2.tauri.app/develop/calling-rust/)、[Tauri 2.0 博客](https://tauri.app/blog/tauri-20/)、[IPC 概念](https://v2.tauri.app/concept/inter-process-communication/) |
| 测试 | 官方 mock runtime（不执行原生 WebView）用于单元/集成测试；前端可用 `mockIPC` + Vitest；E2E 用 WebDriver：WebdriverIO `@wdio/tauri-service` 支持 Windows/Linux/macOS（macOS 通过内置嵌入式 WebDriver server，无需外部驱动） | [Tests](https://v2.tauri.app/develop/tests/)、[Mocking](https://v2.tauri.app/develop/tests/mocking/)、[WebDriver](https://v2.tauri.app/develop/tests/webdriver/) |
| macOS 打包与签名 | `tauri bundle --bundles app,dmg`；`--target universal-apple-darwin` 构建通用二进制（需同时安装 aarch64/x86_64 目标）；官方签名与公证文档（`APPLE_ID`/`APPLE_API_KEY` 等环境变量；Developer ID 证书必须公证）；支持 App Store 配置 | [Distribute](https://v2.tauri.app/distribute/)、[macOS Signing](https://v2.tauri.app/distribute/sign/macos/)、[CLI reference](https://v2.tauri.app/reference/cli/) |
| WebGPU 可用性 | Safari 26.0（macOS 26 / iOS 26 等）新增 WebGPU 支持；gpuweb 实现状态表：macOS 26 起默认启用。旧 macOS（如 14/15）只有 WebGL 2（Safari 15 起支持，且 WebGL 基于 Metal） | [WebKit Safari 26.0](https://webkit.org/blog/17333/webkit-features-in-safari-26-0/)、[gpuweb Implementation Status](https://github.com/gpuweb/gpuweb/wiki/Implementation-Status)、[WebKit Safari 15](https://webkit.org/blog/11989/new-webkit-features-in-safari-15/) |
| `Three.js` | 版本 0.188.0，MIT。`WebGPURenderer` 默认优先 WebGPU，不支持时自动回退 WebGL 2 后端，需 `await renderer.init()`；`Raycaster` 用于鼠标拾取；`OrbitControls` 位于 `examples/jsm/controls/OrbitControls.js` | [npm three](https://registry.npmjs.org/three/latest)、[WebGPURenderer 源码](https://github.com/mrdoob/three.js/blob/dev/src/renderers/webgpu/WebGPURenderer.js)、[Raycaster 源码](https://github.com/mrdoob/three.js/blob/dev/src/core/Raycaster.js)、[OrbitControls](https://github.com/mrdoob/three.js/blob/dev/examples/jsm/controls/OrbitControls.js) |
| `vtk.js` | `@kitware/vtk.js` 38.3.7，BSD-3-Clause。README：目标是 VTK 的子集，提供 WebGL（+WebGPU）3D 渲染，当前重点为 ImageData/PolyData 渲染管线与常用读取器，不追求覆盖 VTK 全部 filters。API 含 `vtkPolyDataMapper`、`vtkColorTransferFunction`、`vtkScalarBarActor`、`vtkCellPicker`、`vtkPointPicker`；仓库已有 `Sources/Rendering/WebGPU/PolyDataMapper` 与 `WebGPU/ScalarBarActor` | [vtk.js README](https://github.com/Kitware/vtk-js/blob/master/README.md)、[npm](https://registry.npmjs.org/@kitware/vtk.js/latest)、[CellPicker](https://kitware.github.io/vtk-js/api/Rendering_Core_CellPicker.html)、[ColorTransferFunction](https://kitware.github.io/vtk-js/api/Rendering_Core_ColorTransferFunction.html)、[ScalarBarActor](https://kitware.github.io/vtk-js/api/Rendering_Core_ScalarBarActor.html) |

### 2.5 Qt 6 + `cxx-qt`（+ 可选 VTK）

| 维度 | 事实 | 来源 |
|---|---|---|
| `cxx-qt` 版本/活跃度 | `cxx-qt 0.10.0`（2026-08-24）；仓库 1,596 stars，最近推送 2026-12-18；下载 385,872。README 明确：“CXX-Qt is in early development and the API changes frequently” | [crates.io cxx-qt](https://crates.io/crates/cxx-qt)、[GitHub API](https://api.github.com/repos/KDAB/cxx-qt)、[cxx-qt README](https://github.com/KDAB/cxx-qt/blob/main/README.md) |
| `cxx-qt` 许可证 | `MIT OR Apache-2.0` | [crates.io cxx-qt](https://crates.io/crates/cxx-qt)、[README SPDX](https://github.com/KDAB/cxx-qt/blob/main/README.md) |
| Qt 版本/平台 | 支持 Qt 5.15 LTS 与所有 Qt 6；CI 覆盖 Linux/Windows/macOS/WASM，其他平台不保证定期测试 | [cxx-qt README](https://github.com/KDAB/cxx-qt/blob/main/README.md) |
| Qt 平台要求 | Qt 6.12 支持 macOS 14.4+（含 macOS 26），Xcode 16+；macOS 应用以 `.app` 包部署，`macdeployqt` 生成自包含 bundle 并可生成 `.dmg` | [Qt for macOS](https://doc.qt.io/qt-6/macos.html) |
| Qt 许可证 | 开源主许可为 LGPLv3；LGPL 下动态链接可保持应用源码闭源，但需提供库源码/书面要约、允许用户替换重链接（LGPLv3 还要求能够运行重链接后的二进制），静态链接可能使应用受 LGPL 约束；部分 Qt 模块仅 GPL；另有商业许可；应用商店规则可能影响 LGPL 使用 | [Qt LGPL obligations](https://www.qt.io/licensing/open-source-lgpl-obligations) |
| 原生菜单/对话框 | `QMenuBar::nativeMenuBar` 在 macOS 默认使用系统全局菜单栏并做菜单合并；`QFileDialog` 默认使用平台原生对话框（可 `DontUseNativeDialog` 关闭） | [QMenuBar](https://doc.qt.io/qt-6/qmenubar.html)、[QFileDialog](https://doc.qt.io/qt-6/qfiledialog.html) |
| 3D 集成 | Qt 侧可用 `QVTKOpenGLNativeWidget`（`QOpenGLWidget` 子类，承载 `vtkGenericOpenGLRenderWindow`）嵌入 VTK；VTK 为 BSD 3-clause 风格许可（`Copyright.txt`）。注意这是 OpenGL 路径而非 wgpu | [QVTKOpenGLNativeWidget](https://vtk.org/doc/nightly/html/classQVTKOpenGLNativeWidget.html)、[VTK Copyright.txt](https://gitlab.kitware.com/vtk/vtk/-/raw/master/Copyright.txt) |
| 测试 | Qt Test 框架（`QTest`）为官方单元测试设施 | [Qt Test Overview](https://doc.qt.io/qt-6/qtest-overview.html) |
| 工程成本 | Rust + C++/Qt 双语言；`cxx-qt-build` 在 Cargo build script 中生成/编译 C++（或 CMake 集成）；macOS 打包需 Qt SDK + `macdeployqt` + 签名/公证 | [cxx-qt README](https://github.com/KDAB/cxx-qt/blob/main/README.md)、[Qt for macOS](https://doc.qt.io/qt-6/macos.html) |

### 2.6 相邻选项（仅作背景）

- `three-d` 0.19.0（MIT，2026-04-17，569k 下载）：README 描述为 OpenGL/WebGL/OpenGL ES 渲染器，可配合 `eframe` 等提供 OpenGL 上下文；并注明 macOS 已弃用 OpenGL，“仍可用但可能无法达到最佳性能”。[three-d README](https://github.com/asny/three-d)、[crates.io](https://crates.io/crates/three-d)
- `Bevy` 0.20.1（MIT OR Apache-2.0，10.41M 下载，50,879 stars）：完整游戏引擎（wgpu 渲染、`bevy_egui`、picking 生态），适合需要场景图/动画/物理的情况，但对本项目的 GUI 需求而言依赖面过大 **[INFERENCE]**。[crates.io bevy](https://crates.io/crates/bevy)、[GitHub bevyengine/bevy](https://github.com/bevyengine/bevy)

---

## 3. 3D 网格渲染与拾取（以 wgpu 视口为中心）

### 3.1 wgpu 基础事实

- 后端：原生 Vulkan、Metal、D3D12、OpenGL；wasm 上 WebGL2 / WebGPU；基于 WebGPU 标准，但为原生 Rust 库。[wgpu README](https://github.com/gfx-rs/wgpu/blob/trunk/README.md)
- 版本：`wgpu 31.0.1`（2026-12-05）；`MIT OR Apache-2.0`；README 注明每个大版本约每 3 个月发布一次破坏性升级。[crates.io wgpu](https://crates.io/crates/wgpu)、[wgpu README](https://github.com/gfx-rs/wgpu/blob/trunk/README.md)
- 核心绘制 API：`RenderPass::set_index_buffer` + `draw_indexed(indices, base_vertex, instances)`；支持实例化与 `base_vertex`。[docs.rs RenderPass](https://docs.rs/wgpu/latest/wgpu/struct.RenderPass.html)
- 默认 limits 中与网格规模直接相关的值：`max_buffer_size = 256 MiB`、`max_storage_buffer_binding_size = 128 MiB`、`max_vertex_buffers = 8`、`max_vertex_attributes = 16`、`max_bind_groups = 4`、`max_storage_buffers_in_vertex_stage = 8`。大于 256 MiB 的网格需拆分 buffer 或申请更高设备 limits。[docs.rs Limits](https://docs.rs/wgpu/latest/wgpu/struct.Limits.html)
- 可选特性（需检查适配器支持）：`MULTI_DRAW_INDIRECT`、`POLYGON_MODE_LINE`（线框显示）、`DEPTH_CLIP_CONTROL` 等。[docs.rs Features](https://docs.rs/wgpu/latest/wgpu/struct.Features.html)
- wgpu 是图形 API 而非场景图/拾取库：官方文档中未提供拾取 API，拾取、高亮、相机控制需在应用层实现 **[INFERENCE]**。

### 3.2 各栈的视口集成方式

- **egui + wgpu**：在 `egui_wgpu::CallbackTrait` 中直接拿到 egui 的 `wgpu::RenderPass<'static>` 与 `CallbackResources`，共享同一个 `wgpu::Device/Queue`（`eframe::Frame::wgpu_render_state` 暴露 `RenderState`）；可先通过 `ui.allocate_exact_size(rect, Sense::drag())` 获取视口矩形与指针交互。[CallbackTrait](https://docs.rs/egui-wgpu/latest/egui_wgpu/trait.CallbackTrait.html)、[custom3d_wgpu.rs](https://github.com/emilk/egui/blob/main/crates/egui_demo_app/src/apps/custom3d_wgpu.rs)、[renderer.rs](https://github.com/emilk/egui/blob/main/crates/egui-wgpu/src/renderer.rs)
- **iced + wgpu**：`shader::Primitive::prepare(device, queue, bounds, viewport)` 上传数据，`render(pipeline, encoder, target, clip_bounds)` 或 `draw(render_pass)` 绘制；同样直接使用 `wgpu::Device/Queue`。[primitive.rs](https://github.com/iced-rs/iced/blob/master/wgpu/src/primitive.rs)
- **Slint + wgpu**：必须启用 `unstable-wgpu-30` 特性，通过 `BackendSelector::require_wgpu_30` 强制 WGPU 后端，再以 `set_rendering_notifier` 渲染 underlay/overlay 或将外部 `wgpu::Texture` 包装为 `slint::Image` 放入 `Image` 控件；API 属 unstable。[Slint wgpu_30](https://docs.slint.dev/latest/docs/rust/slint/wgpu_30/)
- **Tauri + Web**：`WKWebView` 内运行 WebGL 2（Safari 15+，Metal 实现）或 WebGPU（macOS 26+）；`Three.js` 用 `WebGPURenderer`（自动回退 WebGL 2）或 `WebGLRenderer`；`vtk.js` 用 OpenGL/WebGPU 渲染管线。[WebKit Safari 26](https://webkit.org/blog/17333/webkit-features-in-safari-26-0/)、[WebKit Safari 15](https://webkit.org/blog/11989/new-webkit-features-in-safari-15/)、[Three.js WebGPURenderer](https://github.com/mrdoob/three.js/blob/dev/src/renderers/webgpu/WebGPURenderer.js)、[vtk.js README](https://github.com/Kitware/vtk-js/blob/master/README.md)
- **Qt + VTK**：`QVTKOpenGLNativeWidget` 承载 `vtkGenericOpenGLRenderWindow`（OpenGL 路径；macOS 上 OpenGL 已被系统弃用，`three-d` README 也提到性能可能非最优）。[QVTKOpenGLNativeWidget](https://vtk.org/doc/nightly/html/classQVTKOpenGLNativeWidget.html)、[three-d README](https://github.com/asny/three-d)

### 3.3 大网格性能要点

- 优先使用索引绘制（`draw_indexed`）与一次性静态上传；`wgpu` 默认 `max_buffer_size` 为 256 MiB，顶点/索引超限需拆分为多个 buffer 或多个 draw call（或通过 `Limits` 请求更高限制）。[docs.rs Limits](https://docs.rs/wgpu/latest/wgpu/struct.Limits.html)、[docs.rs RenderPass](https://docs.rs/wgpu/latest/wgpu/struct.RenderPass.html)
- 线框/边显示可用 `POLYGON_MODE_LINE` 或单独 line-list pipeline；大规模实例/多批次绘制可用 `MULTI_DRAW_INDIRECT`（需适配器支持）。[docs.rs Features](https://docs.rs/wgpu/latest/wgpu/struct.Features.html)
- 仅结果更新（位移/应力）时只更新顶点属性的动态部分或使用着色器中的变形参数（uniform），避免每帧重建几何缓冲区；**[INFERENCE]** 这是常规渲染优化，需以原型基准验证。
- Web 路线需分别测量 WebGL 2 与 WebGPU（macOS 26+）在 `WKWebView` 中的实际帧率；`vtk.js` 提供 LOD 控制等渲染技术（README 提及），但并未承诺与原生 Metal 等性能 **[INFERENCE]**。[vtk.js README](https://github.com/Kitware/vtk-js/blob/master/README.md)

### 3.4 着色器 / 材质定制

- wgpu 原生：WGSL 着色器 + 自定义 `RenderPipeline`；egui/iced 都允许在回调/`Primitive` 中注册自有 pipeline 与 bind group 资源。结果云图可在顶点属性中携带标量值，由 fragment shader 查 colormap（1D 纹理或 uniform 数组）上色 **[INFERENCE]**。[wgpu README](https://github.com/gfx-rs/wgpu/blob/trunk/README.md)、[CallbackTrait](https://docs.rs/egui-wgpu/latest/egui_wgpu/trait.CallbackTrait.html)、[iced primitive.rs](https://github.com/iced-rs/iced/blob/master/wgpu/src/primitive.rs)
- Web 路线：`vtk.js` 已有 `vtkColorTransferFunction`（色图插值）与 `vtkScalarBarActor`（色标）等现成组件；`Three.js` 通过 `ShaderMaterial`/TSL 自行实现 **[INFERENCE]**。[ColorTransferFunction](https://kitware.github.io/vtk-js/api/Rendering_Core_ColorTransferFunction.html)、[ScalarBarActor](https://kitware.github.io/vtk-js/api/Rendering_Core_ScalarBarActor.html)

### 3.5 相机交互

- egui：视口通过 `allocate_exact_size(..., Sense::drag())` 获取 `Response`，示例中直接使用 `response.drag_motion()` 旋转；滚轮缩放、右键平移可基于 `ui.input(...)` 实现；投影/视图矩阵可复用仓库已有的 `nalgebra 0.35` **[INFERENCE]**。[custom3d_wgpu.rs](https://github.com/emilk/egui/blob/main/crates/egui_demo_app/src/apps/custom3d_wgpu.rs)、本地 `Cargo.toml`
- Three.js：`OrbitControls`（官方 addons）。[OrbitControls.js](https://github.com/mrdoob/three.js/blob/dev/examples/jsm/controls/OrbitControls.js)
- vtk.js：通用交互器/相机组件（渲染窗口体系）。[vtk.js docs](https://kitware.github.io/vtk-js/docs/)
- Qt + VTK：由 `QVTKOpenGLNativeWidget` 与 VTK interactor 处理。[QVTKOpenGLNativeWidget](https://vtk.org/doc/nightly/html/classQVTKOpenGLNativeWidget.html)

### 3.6 拾取与高亮

- **CPU 射线拾取（原生 Rust）**：从相机与鼠标位置构造射线，对网格做 ray-triangle 求交；`parry3d`（0.31.1，Apache-2.0）的 `TriMesh` 提供 BVH 与 `cast_ray_with_culling` 等射线求交接口；仓库使用 `f64`，对应 `parry3d-f64`（0.31.1，Apache-2.0）。也可直接用 `nalgebra` 实现 ray-triangle（Möller–Trumbore）并用网格 BVH 加速 **[INFERENCE]**。[parry3d TriMesh docs](https://docs.rs/parry3d/latest/parry3d/shape/struct.TriMesh.html)、[crates.io parry3d-f64](https://crates.io/crates/parry3d-f64)、[parry3d deps](https://crates.io/api/v1/crates/parry3d/0.31.1/dependencies)
- **GPU ID-buffer 拾取**：在离屏纹理中把每个三角形的拾取 ID 以颜色编码渲染，读取鼠标像素得到拾取目标（需要 `copy_texture_to_buffer` + `map_async` 回读）；适合超大网格但增加一次渲染通道与异步回读延迟 **[INFERENCE]**。
- **高亮**：拾取后在渲染时对命中单元应用独立 pipeline/颜色或叠加线框；egui/iced/wgpu 自研渲染器均可直接控制 **[INFERENCE]**。
- **Web 路线现成实现**：`Three.js` `Raycaster`（文档明确用于 mouse picking）；`vtk.js` `vtkCellPicker` / `vtkPointPicker`。[Raycaster](https://github.com/mrdoob/three.js/blob/dev/src/core/Raycaster.js)、[CellPicker](https://kitware.github.io/vtk-js/api/Rendering_Core_CellPicker.html)、[PointPicker](https://kitware.github.io/vtk-js/api/Rendering_Core_PointPicker.html)
- **Qt + VTK**：VTK 自带 picker 体系（经 `vtkGenericOpenGLRenderWindow` 工作）**[INFERENCE]**。[QVTKOpenGLNativeWidget](https://vtk.org/doc/nightly/html/classQVTKOpenGLNativeWidget.html)

---

## 4. 对比矩阵

| 维度 | egui/eframe | iced | Slint | Tauri 2 + Web | Qt 6 + cxx-qt (+VTK) |
|---|---|---|---|---|---|
| 最新稳定版（快照日） | 0.38.1 (2026-12-15) | 0.14.0 (2025-12-07) | 1.19.1 (2026-11-24) | 2.13.1 (2026-12-12) | cxx-qt 0.10.0 (2026-08-24)；Qt 6.12 |
| 发布节奏 | 高（约 1–2 月） | 低（距上次发布约 1 年，master 活跃） | 高（约 1–2 月） | 高（2.x 频繁补丁；3.0 alpha） | 中 |
| 语言栈 | 纯 Rust | 纯 Rust | Rust + `.slint` | Rust + JS/TS/HTML | Rust + C++/Qt |
| 渲染/3D 集成 | 默认 wgpu；`CallbackTrait` 同通道渲染 / 纹理注册 / EmbeddedView | `shader` 控件自定义 wgpu `Primitive` | `wgpu_30` 需 unstable feature；渲染 notifier/纹理导入 | WKWebView：WebGL 2（旧 macOS）/ WebGPU（macOS 26+）；Three.js/vtk.js | Qt OpenGL + VTK（QVTKOpenGLNativeWidget） |
| 原生 macOS 菜单 | 无（窗口内 MenuBar；issue #3411 open；可用 muda） | 无（无菜单 API） | `MenuBar` 可原生或由 Slint 渲染；支持 macOS 应用菜单 role | 原生菜单一等支持 | QMenuBar 原生全局菜单栏 |
| 原生文件对话框 | `rfd`（第三方） | `rfd`（示例中使用） | 未发现内置 API；需第三方（如 rfd） | 官方 dialog 插件 | QFileDialog 原生默认 |
| 状态管理 | immediate-mode + 应用状态结构体；eframe storage 持久化 | Elm（State/Message/Update） | 属性/回调，组件生成 Rust 结构 | Rust `State`/`Mutex` + 前端自选 | QObject 信号槽 |
| UI 测试 | `egui_kittest`（AccessKit 查询 + wgpu 快照） | `iced_test` Simulator 快照 | `i-slint-backend-testing`（内部 crate，preliminary） | mock runtime + `mockIPC` + WebDriver | Qt Test |
| macOS 打包 | 第三方 cargo-packager（含 egui 示例） | 第三方（通用打包器）**[INFERENCE]** | 官方 macOS 打包指南（XcodeGen+脚本）；cargo-packager 示例 | 官方内置 app/dmg/universal/公证 | Qt 自带 `macdeployqt` |
| 许可证 | MIT OR Apache-2.0 | MIT | GPLv3 / Royalty-free 2.0（需署名）/ 商业 | Apache-2.0 OR MIT（插件同系） | cxx-qt MIT/Apache；Qt LGPLv3/GPL/商业；VTK BSD-3 |
| 社区规模（stars / 下载） | 33,073 / 39.15M | 32,391 / 4.11M | 25,144 / 3.70M | 114,259 / 59.47M | 1,596 / 386k（cxx-qt） |
| 主要风险 | 自研 3D 渲染/拾取工作量；无原生菜单栏；wgpu 版本跟随 egui | 发布滞后、生态较少、wgpu 落后 4 个大版本 | 3D wgpu 集成 unstable；附件署名/许可条款 | 旧 macOS 无 WebGPU；JS 双栈与 IPC；Tauri 3 alpha | 双语言工具链；LGPL 义务；Qt 6.12 要求 macOS 14.4+；cxx-qt API 变动 |

说明：star/下载数为 2026-12-27 通过 GitHub API / crates.io API 读取的快照值，见第 8 节。

---

## 5. 许可证兼容性

| 组件 | 许可证 | 对开源分发（假设仓库最终以 GPL 兼容许可发布） | 对闭源/专有分发 |
|---|---|---|---|
| egui / eframe / egui-wgpu | MIT OR Apache-2.0 | 兼容 | 兼容 |
| iced | MIT | 兼容 | 兼容 |
| Slint | GPLv3 / Slint Royalty-free 2.0 / 商业 | GPLv3 下可用 | Royalty-free 免费但须披露（`AboutSlint` 或徽章），否则需商业许可 |
| Tauri | Apache-2.0 OR MIT | 兼容 | 兼容 |
| Three.js | MIT | 兼容 | 兼容 |
| vtk.js | BSD-3-Clause | 兼容 | 兼容（保留版权声明） |
| wgpu | MIT OR Apache-2.0 | 兼容 | 兼容 |
| rfd | MIT | 兼容 | 兼容 |
| muda / cargo-packager | Apache-2.0 OR MIT | 兼容 | 兼容 |
| parry3d / parry3d-f64 | Apache-2.0 | 兼容 | 兼容 |
| Qt 6 | LGPLv3 / GPLv3 / 商业 | 兼容（GPL 下可用） | LGPLv3 动态链接可闭源，但需履行提供 Qt 源码/可重链接等义务；静态链接或 GPL-only 模块会触发更强义务；可购商业许可 |
| cxx-qt | MIT OR Apache-2.0 | 兼容 | 兼容（受 Qt 许可约束） |
| VTK（C++） | BSD 3-clause 风格 | 兼容 | 兼容 |
| Gmsh | GPL-2.0-or-later + Gmsh exception（仅覆盖与 Netgen/METIS/OpenCASCADE/ParaView 标准发行版的组合） | 兼容 | 该例外**不**覆盖与专有代码一般性链接；若以独立进程调用 `gmsh` 二进制则通常不构成链接（需法务确认）**[INFERENCE]** |

**要点：**

1. **Gmsh 许可证边界：** Gmsh 官方声明其以 GPL 分发，并提供例外条款；例外文本仅允许与 Netgen、METIS、OpenCASCADE、ParaView 标准发行版组合（且需遵守各自许可与 GPL 源码提供要求）。因此 GUI 与 Gmsh 的推荐集成方式是启动 `gmsh` 可执行文件作为子进程、读取 `.msh` 文件（与当前仓库的自研 `.msh` 解析器一致），而非链接 `libgmsh`（除非整个应用采用 GPL 兼容许可）。[gmsh.info](https://gmsh.info/)、[Gmsh LICENSE](https://gmsh.info/LICENSE.txt)、[SPDX Gmsh-exception 文本](https://github.com/spdx/license-list-data/blob/main/text/Gmsh-exception.txt)
2. **当前仓库未声明 license：** `Cargo.toml` 无 `license` 字段且无 `LICENSE` 文件；如需开源分发，所有候选栈（除 Slint 的署名条款与 Qt 的 LGPL 义务外）均为宽松许可，兼容性良好。若未来考虑闭源，应优先排除 Slint Royalty-free 的无署名场景、Qt LGPL/Commercial 决策与 Gmsh 链接问题。
3. **Slint 的 Royalty-free 条款：** “Royalty-free License is free, as long as you disclose that you use Slint (for example with the AboutSlint widget or the Slint badge); without that disclosure, use the Commercial license.” [Slint LICENSE.md](https://github.com/slint-ui/slint/blob/master/LICENSE.md)
4. **Qt LGPL：** 动态链接可保持专有源码，但需提供 Qt 源码/要约、允许用户重链接、附带 LGPL 文本与显著声明；静态链接则应用可能受 LGPL 约束；部分模块仅 GPL；应用商店规则可能与 LGPL 冲突。 [Qt LGPL obligations](https://www.qt.io/licensing/open-source-lgpl-obligations)

---

## 6. 候选排序（面向本项目）

按以下权重评估：3D 视口契合度与性能控制（30%）、macOS 桌面体验（菜单/对话框/打包/签名，20%）、维护活跃度与生态成熟度（20%）、测试与状态可验证性（15%）、许可与工程复杂度（15%）。

| 排名 | 候选 | 综合判断 | 关键依据 |
|---|---|---|---|
| 1 | **eframe/egui + egui_wgpu 自定义 wgpu 视口** | 单语言 Rust、Metal 原生渲染、测试与发布节奏最佳；缺口（原生菜单、打包）均有明确低风险补齐路径 | 默认 wgpu；`CallbackTrait` 同通道渲染；`egui_kittest`；0.38.1 高频发布；MIT/Apache；rfd + cargo-packager |
| 2 | **Tauri 2 + vtk.js（或 Three.js）** | 原生 macOS 菜单/对话框/DMG/公证完备，vtk.js 提供 CAE 结果可视化与拾取现成组件；代价是 JS 双栈、IPC 与旧 macOS 无 WebGPU | WKWebView 不打包运行时；原生菜单/对话框插件；WebGPU 仅 macOS 26+，WebGL 2 回退；vtk.js BSD-3 |
| 3 | **Slint + wgpu** | 声明式 UI 与原生菜单最贴近桌面体验；但 wgpu 3D 集成处于 unstable feature，测试后端为内部 crate，Royalty-free 需署名 | `unstable-wgpu-30` 文档明确可能变更/移除；`MenuBar` 可原生；i-slint-backend-testing 为 internal |
| 4 | **iced + shader 控件** | 架构清晰、`iced_test` 可用；但发布明显滞后（0.14.0 为 2025-12）、wgpu 依赖落后、无原生菜单 | 发布记录；`iced_wgpu 0.14` 依赖 wgpu ^27；无 menu 模块 |
| 5 | **Qt 6 + cxx-qt + VTK** | 最成熟的传统 CAE 组合，但双语言工具链、Qt LGPL 义务、Qt 6.12 要求 macOS 14.4+、cxx-qt API 频繁变动，投入产出比最低 | cxx-qt README “early development” 且 API changes frequently；Qt LGPL 义务；macOS 14.4+ |

**推荐方案：** 以 **egui/eframe + egui_wgpu** 立即可行地推进 v1；将 **Tauri 2 + vtk.js** 作为并行原型唯一需要认真评估的替代方案（尤其当原生 macOS 菜单/打包被列为硬需求，或希望复用 vtk.js 的标量条/拾取组件时）。两者的 3D 性能与拾取体验应以同一个测试网格实测后再定案。

---

## 7. 风险与需用原型验证的问题

1. **大网格性能基准（决定性的原型项）**
   - 用代表性规模（例如 100 万四面体或 200 万三角形网格，以及 10 万单元的实际模型）测量：首次上传耗时、旋转/缩放帧率（Apple Silicon Metal）、内存占用。
   - 验证 wgpu 默认 `max_buffer_size = 256 MiB` 是否触发拆分；测试请求更高 `Limits` 的兼容性。
   - 若同时评估 Tauri：分别在 macOS 26（WebGPU 路径）与 macOS 14/15（WebGL 2 路径）的 WKWebView 中测量 Three.js/vtk.js 帧率与交互延迟。
2. **拾取与高亮的延迟/精度**
   - 对比 CPU BVH 射线（`parry3d-f64`）与 GPU ID-buffer 回读在高面数网格上的延迟；验证单元/节点高亮与结果值查询的正确性（含非凸/退化单元）。
   - 验证屏幕坐标→世界射线的相机矩阵约定（与求解器 `f64` 坐标一致，注意 wgpu 着色器通常用 `f32`）。
3. **原生 macOS 菜单栏要求**
   - 确认产品是否必须使用系统顶部菜单栏；若是，验证 `muda` 与 `winit`/eframe 的集成（AppKit 初始化、About/Hide/Quit 标准菜单、快捷键、与 egui 事件循环协作），并评估维护成本；否则接受窗口内 `MenuBar`。
4. **macOS 打包/签名/公证流程**
   - 用 eframe 二进制实践 `cargo-packager`（或脚本生成 `.app` + Info.plist + 图标）并走通 Developer ID 签名与公证；确认是否需要 universal binary（arm64 + x86_64）。
   - 注意 `cargo-packager` 最近版本 0.11.8（2025-11-27），快照时约一年未发新版，需确认维护状态或准备备用打包脚本。
5. **Gmsh 集成边界与许可证**
   - 原型验证“子进程调用 `gmsh` + 读取 `.msh` + 解析物理组”的端到端流程（生成→求解→在视口显示与拾取）；避免链接 `libgmsh` 以保持专有分发可能性（需法务复核）。
6. **结果渲染保真与交互**
   - 验证位移缩放变形、von Mises 云图 colormap、色标（数值范围、单位、对数/线性）、线框叠加、物理组边界高亮的视觉与性能；对比自研 wgpu shader 与 vtk.js `ColorTransferFunction`/`ScalarBarActor` 的开发量。
7. **测试可行性**
   - 在 CI（headless macOS runner）验证 `egui_kittest` 的 `wgpu` + `snapshot` 能力（是否需要 GPU/软件适配器）；编写 1–2 个真实 UI 测试（打开文件、选择物理组、切换云图字段）确认可维护性。
8. **依赖版本锁定与升级成本**
   - 自研 wgpu 渲染器固定到 `egui-wgpu 0.38.1` 使用的 `wgpu 30.x`（或由 egui 重导出）；跟踪 wgpu 每约 3 个月一个大版本的节奏与 egui 升级滞后。
9. **Tauri 决策触发条件**
   - 若原型确认必须依赖原生系统菜单、系统对话框集成或最简 DMG/公证流程，且 vtk.js 组件复用收益大于 JS 双栈与 IPC 成本，则转向 Tauri 2；同时确认目标用户 macOS 版本分布（macOS 26+ 才可用 WebGPU）。
10. **许可与法律复核**
    - 在开始分发前为 `rust-fem` 明确 `license` 元数据与 `LICENSE` 文件；若采用 Slint 需决定 GPLv3/署名 Royalty-free/商业；若采用 Qt 需评估 LGPL 动态链接合规或商业许可；Gmsh 集成方式由法务确认。

---

## 8. 一手来源清单（快照日 2026-12-27）

**egui / eframe**
- egui README（3D 集成方式、FAQ、rfd）：https://github.com/emilk/egui/blob/main/README.md
- egui CHANGELOG（0.38.0 `EmbeddedView`）：https://github.com/emilk/egui/blob/main/CHANGELOG.md
- eframe README（默认 wgpu、glow 选项、平台）：https://github.com/emilk/egui/blob/main/crates/eframe/README.md
- `egui_wgpu::CallbackTrait`：https://docs.rs/egui-wgpu/latest/egui_wgpu/trait.CallbackTrait.html
- `custom3d_wgpu.rs`：https://github.com/emilk/egui/blob/main/crates/egui_demo_app/src/apps/custom3d_wgpu.rs
- `egui-wgpu/src/renderer.rs`（`register_native_texture`）：https://github.com/emilk/egui/blob/main/crates/egui-wgpu/src/renderer.rs
- `egui_kittest` README：https://github.com/emilk/egui/blob/main/crates/egui_kittest/README.md
- egui demo 状态持久化 `wrap_app.rs`：https://github.com/emilk/egui/blob/main/crates/egui_demo_app/src/wrap_app.rs
- egui 菜单栏参考：https://docs.rs/egui/0.38.1/egui/containers/menu/index.html
- 原生系统菜单栏 issue #3411：https://github.com/emilk/egui/issues/3411
- 文件对话框示例：https://github.com/emilk/egui/blob/main/examples/file_dialog/src/main.rs
- crates.io：https://crates.io/crates/egui 、https://crates.io/crates/eframe 、https://crates.io/crates/egui-wgpu 、https://crates.io/crates/egui_kittest
- 依赖版本：https://crates.io/api/v1/crates/egui-wgpu/0.38.1/dependencies
- 仓库元数据与 releases：https://api.github.com/repos/emilk/egui 、https://github.com/emilk/egui/releases

**iced**
- iced 0.14.0 README：https://github.com/iced-rs/iced/blob/0.14.0/README.md
- iced master Cargo.toml（0.15.0-dev、wgpu 30、rfd）：https://github.com/iced-rs/iced/blob/master/Cargo.toml
- shader 控件文档：https://docs.rs/iced/0.14.0/iced/widget/shader/index.html
- `custom_shader` 示例：https://github.com/iced-rs/iced/blob/master/examples/custom_shader/src/scene.rs
- `wgpu/src/primitive.rs`：https://github.com/iced-rs/iced/blob/master/wgpu/src/primitive.rs
- `editor` 示例（rfd）：https://github.com/iced-rs/iced/blob/master/examples/editor/src/main.rs
- `iced_test` Simulator：https://github.com/iced-rs/iced/blob/master/test/src/simulator.rs
- iced 0.14.0 模块列表：https://docs.rs/iced/0.14.0/iced/
- crates.io 与版本：https://crates.io/crates/iced 、https://crates.io/api/v1/crates/iced/versions 、https://crates.io/crates/iced_test 、https://crates.io/api/v1/crates/iced_wgpu/0.14.0/dependencies
- releases：https://github.com/iced-rs/iced/releases

**Slint**
- Slint README：https://github.com/slint-ui/slint/blob/master/README.md
- 许可证：https://github.com/slint-ui/slint/blob/master/LICENSE.md 、https://slint.dev/pricing 、https://crates.io/crates/slint
- MenuBar/Window 参考（原生/由 Slint 渲染、macOS 应用菜单）：https://docs.slint.dev/latest/docs/slint/reference/window/window/
- `wgpu_30` 模块与 `BackendSelector`：https://docs.slint.dev/latest/docs/rust/slint/wgpu_30/ 、https://docs.slint.dev/latest/docs/rust/slint/struct.BackendSelector
- 后端与渲染器：https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/ 、https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backend_winit/
- macOS 打包：https://docs.slint.dev/latest/docs/slint/guide/platforms/desktop/packaging/macos/
- 测试后端：https://docs.rs/i-slint-backend-testing/latest/i_slint_backend_testing/ 、https://crates.io/crates/i-slint-backend-testing
- 依赖与版本：https://crates.io/api/v1/crates/slint/1.19.1/dependencies 、https://crates.io/api/v1/crates/slint 、https://github.com/slint-ui/slint/releases

**Tauri**
- 架构与 Process Model（系统 WebView、不打包、平台差异）：https://tauri.app/concept/architecture/ 、https://v2.tauri.app/concept/process-model/
- WebView 版本（macOS WKWebView）：https://v2.tauri.app/reference/webview-versions/
- 前置条件（macOS 10.15+）：https://v2.tauri.app/start/prerequisites/
- Calling Rust（`tauri::ipc::Response` 原始字节）：https://v2.tauri.app/develop/calling-rust/
- IPC 重写/原始负载：https://tauri.app/blog/tauri-20/ 、https://v2.tauri.app/concept/inter-process-communication/
- 原生菜单：https://v2.tauri.app/learn/window-menu/
- Dialog 插件：https://v2.tauri.app/plugin/dialog/
- 状态管理：https://v2.tauri.app/develop/state-management/
- 测试：https://v2.tauri.app/develop/tests/ 、https://v2.tauri.app/develop/tests/mocking/ 、https://v2.tauri.app/develop/tests/webdriver/
- 分发与 macOS 签名/公证：https://v2.tauri.app/distribute/ 、https://v2.tauri.app/distribute/sign/macos/
- CLI（`universal-apple-darwin`、bundles）：https://v2.tauri.app/reference/cli/
- 版本与仓库：https://crates.io/api/v1/crates/tauri/versions 、https://crates.io/api/v1/crates/tauri-plugin-dialog/versions 、https://api.github.com/repos/tauri-apps/tauri

**Web 引擎与前端 3D**
- WebKit Safari 26.0（WebGPU）：https://webkit.org/blog/17333/webkit-features-in-safari-26-0/
- gpuweb Implementation Status：https://github.com/gpuweb/gpuweb/wiki/Implementation-Status
- WebKit Safari 15（WebGL2 + Metal）：https://webkit.org/blog/11989/new-webkit-features-in-safari-15/
- Three.js `WebGPURenderer`：https://github.com/mrdoob/three.js/blob/dev/src/renderers/webgpu/WebGPURenderer.js
- Three.js `Raycaster`：https://github.com/mrdoob/three.js/blob/dev/src/core/Raycaster.js
- Three.js `OrbitControls`：https://github.com/mrdoob/three.js/blob/dev/examples/jsm/controls/OrbitControls.js
- Three.js npm：https://registry.npmjs.org/three/latest
- vtk.js README：https://github.com/Kitware/vtk-js/blob/master/README.md
- vtk.js API：https://kitware.github.io/vtk-js/api/Rendering_Core_CellPicker.html 、https://kitware.github.io/vtk-js/api/Rendering_Core_PointPicker.html 、https://kitware.github.io/vtk-js/api/Rendering_Core_ColorTransferFunction.html 、https://kitware.github.io/vtk-js/api/Rendering_Core_ScalarBarActor.html
- vtk.js npm：https://registry.npmjs.org/@kitware/vtk.js/latest

**wgpu 与 Rust 3D 基础**
- wgpu README（后端、3 个月破坏性发布节奏）：https://github.com/gfx-rs/wgpu/blob/trunk/README.md
- `Limits` 默认值：https://docs.rs/wgpu/latest/wgpu/struct.Limits.html
- `RenderPass::draw_indexed`：https://docs.rs/wgpu/latest/wgpu/struct.RenderPass.html
- `Features`：https://docs.rs/wgpu/latest/wgpu/struct.Features.html
- crates.io：https://crates.io/crates/wgpu 、https://crates.io/crates/parry3d 、https://crates.io/crates/parry3d-f64
- parry3d `TriMesh`：https://docs.rs/parry3d/latest/parry3d/shape/struct.TriMesh.html

**Qt / cxx-qt / VTK**
- cxx-qt README（Qt 版本、CI、early development）：https://github.com/KDAB/cxx-qt/blob/main/README.md
- cxx-qt crates.io：https://crates.io/crates/cxx-qt
- Qt for macOS（Qt 6.12、macOS 14.4+、macdeployqt、bundle/dmg）：https://doc.qt.io/qt-6/macos.html
- Qt LGPL 义务：https://www.qt.io/licensing/open-source-lgpl-obligations
- QMenuBar（nativeMenuBar）：https://doc.qt.io/qt-6/qmenubar.html
- QFileDialog（默认原生）：https://doc.qt.io/qt-6/qfiledialog.html
- Qt Test：https://doc.qt.io/qt-6/qtest-overview.html
- QVTKOpenGLNativeWidget：https://vtk.org/doc/nightly/html/classQVTKOpenGLNativeWidget.html
- VTK Copyright.txt（BSD 3-clause 风格）：https://gitlab.kitware.com/vtk/vtk/-/raw/master/Copyright.txt

**Gmsh 与其他**
- Gmsh 官网（GPL 声明）：https://gmsh.info/
- Gmsh LICENSE：https://gmsh.info/LICENSE.txt （本网络环境无法直连，文本经 SPDX 数据核对）
- SPDX Gmsh-exception 文本：https://github.com/spdx/license-list-data/blob/main/text/Gmsh-exception.txt
- rfd：https://crates.io/crates/rfd
- muda：https://github.com/tauri-apps/muda 、https://crates.io/crates/muda
- cargo-packager：https://github.com/crabnebula-dev/cargo-packager 、https://crates.io/crates/cargo-packager
- three-d：https://github.com/asny/three-d 、https://crates.io/crates/three-d
- Bevy：https://github.com/bevyengine/bevy 、https://crates.io/crates/bevy
