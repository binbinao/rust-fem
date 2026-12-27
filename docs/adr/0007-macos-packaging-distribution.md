# macOS 首版采用 cargo-packager 与分阶段打包/公证门禁

首版桌面前端（`crates/rust-fem-gui`）需要可在 macOS arm64 上运行的本地应用产物，但当前仓库没有 LICENSE、没有 git remote，且本机没有可用的 Developer ID 签名身份（`security find-identity` 为 0）。`eframe`/`egui` 本身不带打包器，`cargo-packager 0.11.8`（Apache-2.0 OR MIT）官方文档列出 egui 示例并支持 macOS `.app`/`.dmg`。我们决定使用 `cargo-packager` 生成 **arm64-only** 的 `.app` + `.dmg`（product name `rust-fem Pre/Post`，binary `rust-fem-gui`，bundle ID `com.rustfem.prepost` 占位，最低部署目标 macOS 11.0 Big Sur，图标先占位、最终资产实现阶段补齐），并采用分阶段签名策略：首版 v0.1 为 ad-hoc 签名、不公证的本地/小范围验证产物；首次面向公众分发前执行 Developer ID 签名、嵌套项逐个签名、notarytool 公证、staple 与验证门禁。公开后通过 GitHub Releases 分发 `.dmg`（附 SHA-256），不做 Mac App Store 版本，首版不内置自动更新，也不把 CI/签名自动化作为当前交付门槛。

## 决策要点

- 打包工具：`cargo-packager` 作为唯一入口，配置入库；不写自定义 Info.plist/打包脚本。
- 目标架构/最低版本：仅 arm64（无 universal/Intel）；最低部署目标 macOS 11.0（验证基线仍为 macOS 27 arm64，未在旧系统实测，发布前按依赖实际最低支持再确认）。
- 首版基线：ad-hoc 签名 `.app` + `.dmg`，发布说明注明 quarantine 处理（右键 Open 或 `xattr -dr com.apple.quarantine`）。
- 公开发布门禁：
  - 仅用 Developer ID Application 证书；证书/私钥与 notarization 凭据（App Store Connect API Key 或 Apple ID 应用专用密码）存钥匙串或 CI secrets，不提交仓库。
  - 先对嵌套动态库/框架/helper 逐个 `codesign --options runtime --timestamp`，再签 `.app` 主体；禁用 `codesign --deep`。
  - `xcrun notarytool submit ... --wait` → `xcrun stapler staple` → `codesign --verify --deep --strict --verbose=2` + `spctl -a -vv`。
  - 启用 Hardened Runtime；初始不添加 JIT/disable-library-validation 等放宽 entitlements，遇到 wgpu/依赖加载问题才最小化添加并记录。
- 分发/更新：GitHub Releases 上传 `.dmg` + SHA-256；无 Mac App Store；无内置自动更新（后续再评估 Sparkle 或打包器 updater）；版本从 SemVer `0.1.0` 起并与 Cargo 版本对齐；当前无 remote，先本地产出，公开前接通 Releases。
- 自动化：CI/签名自动化留到公开签名发布时（macOS runner + secrets）；发布检查清单写入 `docs/`；`com.rustfem.prepost` 正式签名前允许修改。

## Considered Options

- 自定义 `.app`/Info.plist/图标脚本：控制力强但重复维护打包器已有能力，签名/嵌套脚本易漂移。
- 首版就要求 Developer ID 签名 + 公证：更安全可直接公开分发，但当前无证书/账号，阻塞本地快速迭代。
- Universal binary / Intel 支持：覆盖更多机器，但首版需双架构构建与测试，超出 macOS arm64 优先范围。
- Mac App Store：分发获客便利，但 App Sandbox 会严重限制外部 `gmsh` 子进程与文件工作流，且需 Apple 审核。
- 内置自动更新（Sparkle/updater）：体验更好，但首版增加更新签名/回滚/密钥管理面，应先手动 DMG 更新。
