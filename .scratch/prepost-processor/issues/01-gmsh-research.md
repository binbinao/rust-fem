# Gmsh 集成机制、许可与 macOS 环境调研

Type: research
Status: resolved

## Question

对照一手来源调研，为 Gmsh 集成架构决策提供事实依据：

1. 本机 `/opt/homebrew/bin/gmsh` 的版本、编译特性（是否含 OpenCASCADE/OCC、FLTK GUI 等）、动态库/链接形态，以及 Homebrew 安装布局。
2. Gmsh 官方 API 与集成选项：C++ API、C API、Python API、内置 FLTK GUI；各选项对 Rust 桌面应用的可用性。
3. Rust 生态中可用的 Gmsh 绑定/FFI 方案（如 `gmsh-sys` 等 crate）的维护状态、支持平台、接口完整度与打包/动态库加载要求。
4. Gmsh 网格格式（2.2 ASCII vs 4.x）及 Physical Group 相关 API；在现有 `rust-fem` parser 只支持 Gmsh 2.2 ASCII 的前提下，评估直接升级 parser、经 Gmsh 转换/写 2.2，或经 API 直接构造 mesh 等兼容/演进选项。
5. 进程内调用 Gmsh API vs 以子进程调用 `gmsh` CLI 的差异：线程安全、崩溃隔离、进度/取消、macOS app bundle 内动态库依赖与分发复杂度。
6. Gmsh 的许可证条款（GPL-2.0-or-later 或其它）以及在不同集成/分发方式（直接链接 dylib/FFI、子进程调用、仅使用其输出）下对开源/闭源分发的影响；OCC 内核相关许可。

产出：带来源引用的调研 Markdown，每条 claim 可追溯到一手来源。

## Answer

Findings 保存在一次性分支 `research/gmsh-integration` 的 `docs/research/gmsh-integration.md`（本地分支，仓库无 remote；查看：`git show research/gmsh-integration:docs/research/gmsh-integration.md`）。

关键结论：
- 本机 Homebrew `gmsh 5.0.0_1`（`5.0.0-git`）为 arm64-only，含 OpenCASCADE 8.0.2 + FLTK 1.4.5，提供 `libgmsh.5.0.0.dylib`/`libgmsh.a` 与 C/C++ 头文件；依赖闭包约 82.6 MB。
- 官方无 Rust API；现成 Rust 绑定（`gmsh-sys`/`rgmsh`/`sys-gmsh`/`gmsh_ffi`）在维护状态、平台或版本上均不满足当前 Gmsh 5.0.0 的可靠集成。
- Gmsh 5 默认写 MSH 4.2 ASCII；写 2.2 需显式设置 `Mesh.MshFileVersion=2.2`、`Mesh.Binary=0`、`Mesh.SaveAll=1`，并让 parser 处理重复元素/过滤未分组项。
- 进程内 API 为全局状态、无进度/取消回调、崩溃会拖垮宿主；子进程 `gmsh` CLI 可 kill、有 exit code、便于隔离。
- 许可：`LICENSE.txt` 为 GPL-2.0-or-later + 有限例外（Netgen/METIS/OCC/ParaView 等组合），Python 包元数据写 AGPLv3+ 存在不一致；GNU GPL FAQ 下动态链接仍构成 combined work，简单 fork/exec 子进程通常独立；OCC 为 LGPL-2.1 + 头文件例外。仓库当前无 LICENSE 声明。
- 官方 `gmsh::graphics::drawInCurrentContext` 可在调用方 OpenGL 3.3 上下文绘制，但 FLTK 仅在主线程运行且无原生窗口嵌入 API。

决策启示（[推断]）：潜在闭源/未定许可证时优先子进程 `gmsh` CLI + 文件交换；接受 GPL 开源时可进程内集成但需自管绑定与打包；短期强制 2.2 输出，中期考虑升级 parser 到 4.x（`mshio` 仅 4.1）；GUI 不要假设可嵌入 Gmsh FLTK 面板。
