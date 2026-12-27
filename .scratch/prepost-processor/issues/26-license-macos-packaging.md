# 26: 许可证与 macOS Ad-hoc 打包/发布门禁文档

**What to build:** 项目补齐 `MIT OR Apache-2.0` 许可证文件与 Cargo 元数据，并能通过 `cargo-packager` 生成 arm64 的 ad-hoc 签名 `.app` + `.dmg`（macOS 11.0+，首版不捆绑 Gmsh）；分发文档记录 Public Release Gate 的 Developer ID 签名、公证、Hardened Runtime、GitHub Releases 与 quarantine 处理步骤，并完成打包 `.app` 的用户路径冒烟。

**Blocked by:**
- 20 — 从 CAD / `.geo` 生成 Mesh（两阶段 Gmsh、物理组与取消）
- 21 — Boundary Conditions 与 Loads 编辑及视口选择绑定
- 24 — 节点探针与 Max/Min 极值节点定位

**Status:** ready-for-agent

验收标准：

- [ ] 根目录新增 `LICENSE-MIT` 与 `LICENSE-APACHE`，版权行使用 `Copyright (c) 2026 rust-fem contributors`（占位注释说明公开前可替换）；根 crate 与 workspace 成员的 `Cargo.toml` 统一声明 `license = "MIT OR Apache-2.0"`。
- [ ] `cargo-packager` 配置入库并成功生成 arm64 `.app` + `.dmg`（ad-hoc 签名、不公证）：product name `rust-fem Pre/Post`、binary `rust-fem-gui`、bundle ID `com.rustfem.prepost` 占位、最低部署目标 macOS 11.0、图标提供可用占位资产且不阻塞构建；配置不捆绑 Gmsh。
- [ ] 文档（`docs/user-testing-guide.md` GUI 章节 + 发布检查清单）包含：ad-hoc 构建的 quarantine 处理说明（右键 Open 或 `xattr -dr com.apple.quarantine`）；Public Release Gate 步骤——Developer ID Application 证书、证书/私钥与 notarization 凭据不入库、嵌套项逐个 `codesign --options runtime --timestamp`（禁用 `--deep`）、`notarytool submit --wait`、`stapler staple`、`codesign --verify --deep --strict --verbose=2` 与 `spctl -a -vv`、Hardened Runtime 最小 entitlements、GitHub Releases 上传 `.dmg` + SHA-256；明确首版不做 Mac App Store、不内置自动更新、不把 CI/签名自动化作为门槛。
- [ ] 对生成的 `.app` 完成冒烟检查：启动、打开示例 Analysis Case、基础编辑、Check/Solve、结果显示与节点探针、Gmsh 缺失安装提示；冒烟结果记录在发布检查文档。
- [ ] `cargo fmt --all -- --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test --workspace` 通过；不引入 Gmsh 捆绑或 GPL 代码；无签名身份也可验证的 ad-hoc 流程与文档到位。
