# 首版不随 `.app` 捆绑 Gmsh，保持为用户外部前提

Gmsh 采用 GPL-2.0-or-later（仅有限第三方组合例外；部分 contrib 组件为 AGPL v3+），Homebrew 本机 bottle 为 arm64-only、minos 27.0、adhoc 签名、约 100.7MB 并依赖约 40 个绝对路径 dylib。把 `gmsh` 可执行文件及其动态依赖放进 `.app` 仍需履行 GMSH GPL 分发义务（GPL 文本、对应源码获取方式、组件许可），并处理 `@rpath`/`@loader_path` 重定位、逐项签名与公证。结合 ADR-0003 的子进程 + 文件交换边界，我们决定首版**不捆绑 Gmsh**，继续把已安装的 `gmsh` CLI（>= 4.0）作为用户本机前提：按 `RUST_FEM_GMSH` → `PATH` → macOS Homebrew 路径（`/opt/homebrew/bin/gmsh`、`/usr/local/bin/gmsh`）发现；缺失或版本过低时返回明确诊断并给出安装引导（如 `brew install gmsh` 或从 gmsh.info 安装并设置 `RUST_FEM_GMSH`）。应用包因此不承担 Gmsh 及其 contrib 组件的分发义务，也避免 dylib 重定位与签名复杂度。未来若要做“开箱即用”捆绑，需单独评审 GPL/AGPL 合规、源码提供方式、动态库重定位与签名方案。

## Considered Options

- 随 `.app` 捆绑固定版本 `gmsh` CLI + 动态依赖：开箱即用，但需满足 GPL/AGPL 源码与许可分发、重定位 40 个 dylib、逐项签名/公证，且 Homebrew bottle 为 arm64/minos 27。
- 随应用提供可选下载器/安装器：下载安装体验好，但首版增加更新/校验/网络面，且分发 Gmsh 仍涉及 GPL 义务。
- 仅依赖用户自装 CLI（选定）：产物与合规最简单，代价是用户需自行安装 Gmsh（UI 提供诊断与引导）。
