# macOS 应用打包、签名公证与 Gmsh 捆绑策略

Type: grilling
Status: resolved
Blocked by: 06

## Question

基于 [GUI 技术栈、3D 视口与应用架构定案](./06-gui-architecture.md) 与 [Gmsh 集成架构与 CAD/网格流水线](./05-gmsh-architecture.md) 的决策，定案首次分发时的 macOS 打包与分发策略：

- 打包工具与产物：使用 `cargo-packager` 还是自定义 `.app`/Info.plist/图标脚本；是否生成 `.dmg`；目标架构仅 arm64 还是 universal binary；最低 macOS 版本。
- 代码签名与公证：Developer ID 签名、嵌套内容逐个 `codesign`、`notarytool` 公证与 staple 流程；首版是否要求可分发已签名应用。
- Gmsh 可执行文件与依赖：是否随 `.app` 捆绑 `gmsh` 及其动态依赖（若捆绑，如何改写 `@rpath`/`@loader_path`、逐项签名并履行 GPL 分发义务：GPL 文本、对应源码提供方式）；或继续要求用户自装 `gmsh`（PATH / `RUST_FEM_GMSH`）并在 UI 给出安装引导。
- 应用分发渠道/更新方式与 `rust-fem` 自身许可证补齐需求（分发前）。

产出：决策记录写入该 ticket 的 `## Answer`；被确认的领域术语更新到 `GLOSSARY.md`；不可逆的决策按 ADR 标准写入 `docs/adr/`。

## Answer

### 事实基线（查证）
- 当前仓库没有 `LICENSE` 文件，`Cargo.toml` 无 `license` 字段；无 git remote；本机 `security find-identity -v -p codesigning` 显示 `0 valid identities found`。
- `cargo-packager 0.11.8`（Apache-2.0 OR MIT）支持 macOS `.app`/`.dmg`，README 提供 egui 示例；eframe/egui 本身无打包器。
- Gmsh 为 GPL-2.0-or-later（有限第三方组合例外，部分 contrib 为 AGPL v3+）；本机 Homebrew `gmsh` 为 arm64-only、minos 27.0、adhoc 签名、约 100.7MB、约 40 个绝对路径 dylib 依赖。已在 ticket 05 定案子进程 CLI + 文件交换（ADR-0003）。

### 分发、签名与公证（分阶段）
- **首版 v0.1（本地/小范围验证）**：产出 **ad-hoc 签名**的 arm64 `.app` + `.dmg`，不做 Apple notarization，不需要 Apple Developer 账号；发布说明注明下载后的 quarantine 处理（首次打开右键 Open，或 `xattr -dr com.apple.quarantine`）。
- **公开/外部分发前门禁（Public Release Gate）**：
  - 使用 **Developer ID Application** 证书；证书/私钥放发布者钥匙串或 CI secrets，**不提交仓库**；notarization 使用 App Store Connect API Key（或 Apple ID 应用专用密码），凭据只存环境变量/CI secrets。
  - 嵌套代码逐个 `codesign --options runtime --timestamp` 签名，再签 `.app` 主体；**禁用 `codesign --deep`**（macOS 13 起弃用）。
  - `xcrun notarytool submit ... --wait` → `xcrun stapler staple` 到 `.app`/`.dmg` → `codesign --verify --deep --strict --verbose=2` + `spctl -a -vv` 验证。
  - 启用 Hardened Runtime；初始不申请 JIT/disable-library-validation 等放宽 entitlements，只有实际遇到 wgpu/依赖加载问题才最小化添加并记录原因。

### Gmsh：首版不捆绑（Gmsh Prerequisite）
- 首版**不随 `.app` 捆绑** Gmsh；继续依赖用户本机已安装的 `gmsh` CLI（>= 4.0），发现顺序 `RUST_FEM_GMSH` → `PATH` → macOS `/opt/homebrew/bin/gmsh`、`/usr/local/bin/gmsh`。
- 缺失或版本过低时给出明确诊断与安装引导（如 `brew install gmsh`，或从 gmsh.info 安装并设置 `RUST_FEM_GMSH`）。
- `.app` 不承担 Gmsh 的 GPL/AGPL 分发义务，也避免 40 个 dylib 的 `@rpath`/`@loader_path` 重定位与逐项签名；未来若考虑“开箱即用”捆绑，另行评审 GPL/AGPL 合规、源码提供方式与签名/重定位方案。

### 打包工具、产物与元数据
- 采用 **`cargo-packager`** 作为唯一打包入口（配置入库，不手写自定义 Info.plist/打包脚本），生成 macOS **arm64 `.app` + `.dmg`**；不出 universal binary / Intel 版。
- 元数据暂定：product name **`rust-fem Pre/Post`**、binary **`rust-fem-gui`**、bundle ID **`com.rustfem.prepost`**（占位，正式签名前可改）、图标先用占位/生成图标（最终图标资产实现阶段补齐）。

### 目标架构与最低 macOS
- 首版**仅 arm64（Apple Silicon）**；最低部署目标暂定 **macOS 11.0（Big Sur）**。
- 验证基线为 macOS 27 arm64，未在旧系统实测；发布前按依赖实际最低支持再确认，必要时上调。

### 分发渠道、更新、自动化与版本
- 公开后通过 **GitHub Releases** 分发 `.dmg`（附 SHA-256 校验值）；**不做 Mac App Store 版本**（避免 App Sandbox 与外部 `gmsh` 子进程/文件工作流冲突）。
- 首版**不内置自动更新**：用户手动下载新版 `.dmg` 覆盖安装；后续按需评估 Sparkle 或打包器 updater。
- 当前无 git remote：之前仅产出本地 `.app`/`.dmg`；首次公开分发前接通 GitHub 仓库/Releases。
- 不把 CI/签名自动化作为当前交付门槛：本地运行 `cargo-packager` 生成 ad-hoc 构建并手工验证；公开签名发布时再配置 macOS runner + 证书/公证 secrets 自动化；发布检查清单写入 `docs/`。
- 版本从 **`0.1.0`** 起遵循 SemVer，与根 `Cargo.toml`/workspace 成员 `version` 对齐。

### 许可证补齐
- 项目采用 **`MIT OR Apache-2.0`** 双许可；首次分发前必做：根目录添加 `LICENSE-MIT`、`LICENSE-APACHE`，根 crate 与 workspace 成员 `Cargo.toml` 统一 `license = "MIT OR Apache-2.0"`。
- 版权行暂用 **`Copyright (c) 2026 rust-fem contributors`**（公开前如有确定的个人或组织名称可替换）。
- 本 map 只记录决策与需求；LICENSE 文件由后续实现阶段落地并列入分发前检查项。

### 风险与未验证项
- 本机目前无 Developer ID 身份与公证凭据；公开签名/公证流程需在具备 Apple Developer Program 账号与证书后验证。
- Homebrew Gmsh bottle 当前为 arm64-only、minos 27.0；最低支持 macOS 11.0 的用户可能需要自行从源码/官方 SDK 安装 Gmsh，需在安装引导中说明。
- macOS 11–26 兼容性未实测；最终图标、bundle ID 定稿、CI secrets 配置与发布清单文档留待实现/公开发布阶段。

### ADR
- [`docs/adr/0007-macos-packaging-distribution.md`](../../../docs/adr/0007-macos-packaging-distribution.md)
- [`docs/adr/0008-gmsh-external-prerequisite.md`](../../../docs/adr/0008-gmsh-external-prerequisite.md)
- [`docs/adr/0009-project-license-mit-apache.md`](../../../docs/adr/0009-project-license-mit-apache.md)
