# macOS 发布检查清单（v0.1 预览版）

本清单记录 `rust-fem Pre-Post` 桌面端的 ad-hoc 构建、验证、GitHub Releases 发布步骤，以及公开分发前必须完成的 **Public Release Gate**。

## 构建配置

- 打包入口：`cargo-packager 0.11.8`（唯一打包入口，配置在 `crates/rust-fem-gui/Cargo.toml` 的 `[package.metadata.packager]`，不手写 Info.plist/打包脚本）。
- 产物：arm64-only 的 `.app` + `.dmg`，输出到仓库根目录 `dist/`（已加入 `.gitignore`）。
- 元数据：窗口标题 `rust-fem Pre/Post`；bundle/DMG 文件名使用 `rust-fem Pre-Post`（macOS 文件名不允许 `/`，`cargo-packager` 用 product name 作为文件名）；binary `rust-fem-gui`；bundle ID `com.rustfem.prepost`（占位）；最低系统 macOS 11.0。
- 图标：`assets/icons/icon.icns`（由 `assets/icons/icon.png` 生成的占位图标）。
- 签名：首版 `[package.metadata.packager.macos] signing-identity = "-"`，即 ad-hoc 签名，不做公证。
- Gmsh：**不捆绑**；运行时要求用户自装 Gmsh CLI >= 4.0（发现顺序 `RUST_FEM_GMSH` → `PATH` → `/opt/homebrew/bin/gmsh` → `/usr/local/bin/gmsh`），缺失时给出安装引导。
- 许可证：`MIT OR Apache-2.0`，根目录 `LICENSE-MIT`、`LICENSE-APACHE`、`NOTICE`（版权行为占位，公开前可按实际法律实体替换）。

## 本地 ad-hoc 构建

```bash
# 一次性安装打包工具
cargo install cargo-packager --version 0.11.8 --locked

# 从仓库根目录构建 .app + .dmg（before-packaging-command 会构建 release 二进制）
cargo packager --release -p rust-fem-gui

# 生成 GitHub 上传用无空格别名与 SHA-256 校验文件
cd dist
cp "rust-fem Pre-Post_0.1.0_aarch64.dmg" "rust-fem-prepost_0.1.0_aarch64.dmg"
shasum -a 256 "rust-fem-prepost_0.1.0_aarch64.dmg" > "rust-fem-prepost_0.1.0_aarch64.dmg.sha256"
shasum -a 256 -c "rust-fem-prepost_0.1.0_aarch64.dmg.sha256"
```

> GitHub Releases 会把上传文件名中的空格改写为点号，导致 `.sha256` 内的文件名与下载名不一致；因此发布资产统一使用无空格的 `rust-fem-prepost_<version>_aarch64.dmg` 别名，本地 `cargo-packager` 产物仍保留 `rust-fem Pre-Post_<version>_aarch64.dmg`（应用包文件名 `rust-fem Pre-Post.app`）。

构建后检查：

```bash
APP="dist/rust-fem Pre-Post.app"
lipo -info "$APP/Contents/MacOS/rust-fem-gui"          # 期望: arm64
codesign --verify --deep --strict --verbose=2 "$APP"   # 期望通过（ad-hoc）
codesign -dv --verbose=2 "$APP"                         # 期望 Signature=adhoc / flags=adhoc,runtime
plutil -p "$APP/Contents/Info.plist"                    # 核对名称/ID/版本/最低系统/图标
find "$APP" -iname '*gmsh*'                             # 期望无结果（Gmsh 不捆绑）
hdiutil verify "dist/rust-fem Pre-Post_0.1.0_aarch64.dmg"
```

## 下载与首次启动（quarantine 处理）

ad-hoc 签名的应用在下载后会被 Gatekeeper 标记 quarantine，首次启动需用户手动放行：

- **推荐**：在 Finder 中右键 `rust-fem Pre-Post.app` →「打开」→ 确认打开。
- **命令行**：
  ```bash
  xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"
  ```

环境要求：Apple Silicon（arm64）、macOS 11.0 或更新版本；Gmsh CLI >= 4.0（`brew install gmsh` 或设置 `RUST_FEM_GMSH`）。

## Public Release Gate（公开/外部分发前）

当前 ad-hoc 产物仅用于本地/小范围验证；公开分发前必须完成以下门禁：

1. **Developer ID Application 证书**：证书与私钥放发布者钥匙串或 CI secrets，**禁止提交仓库**。将 `signing-identity` 从 `"-"` 改为 `Developer ID Application: <TEAM_NAME> (<TEAM_ID>)`（或由发布流水线注入对应签名配置）。
2. **Notarization 凭据**：App Store Connect API Key 或 Apple ID 应用专用密码只存环境变量/CI secrets，不写入配置或仓库。
3. **嵌套代码逐个签名**：对 bundle 内所有 Mach-O/嵌套项逐个执行 `codesign --options runtime --timestamp`，再签 `.app` 主体；**禁用 `codesign --deep`**（macOS 13 起弃用）。启用 Hardened Runtime；初始不添加放宽 entitlements，只有实际遇到 wgpu/依赖加载问题才最小化添加并记录原因。
4. **公证与装订**：
   ```bash
   xcrun notarytool submit <archive-or-dmg> --wait
   xcrun stapler staple "rust-fem Pre-Post.app"
   xcrun stapler staple "rust-fem Pre-Post_<version>_aarch64.dmg"
   ```
5. **验证**：
   ```bash
   codesign --verify --deep --strict --verbose=2 "rust-fem Pre-Post.app"
   spctl -a -vv "rust-fem Pre-Post.app"
   spctl -a -vv -t open --context context:primary-signature "rust-fem Pre-Post_<version>_aarch64.dmg"
   ```
6. **GitHub Releases**：上传 `.dmg` 与对应的 `.sha256` 文件；发布说明附 quarantine 说明、最低 macOS/arm64 限制、外部 Gmsh 要求与 SHA-256 校验命令。
7. **明确不做**：Mac App Store 版本、内置自动更新、把 CI/签名自动化作为当前交付门槛（公开签名发布时再配置 macOS runner + secrets）。

## 冒烟检查记录（v0.1.0 预览版）

- [x] `cargo packager --release -p rust-fem-gui` 成功生成 `dist/rust-fem Pre-Post.app` + `dist/rust-fem Pre-Post_0.1.0_aarch64.dmg`。
- [x] `lipo -info` 确认二进制为 arm64；`LC_BUILD_VERSION minos 11.0`；`codesign --verify --deep --strict` 通过；`codesign -dv` 显示 `Signature=adhoc`、`flags=0x10002(adhoc,runtime)`。
- [x] `Info.plist` 核对：`CFBundleDisplayName=rust-fem Pre-Post`、`CFBundleIdentifier=com.rustfem.prepost`、`CFBundleShortVersionString=0.1.0`、`LSMinimumSystemVersion=11.0`、`CFBundleIconFile=icon.icns`、`LSApplicationCategoryType=public.app-category.developer-tools`。
- [x] 应用包内未包含 Gmsh；`otool -L` 仅系统框架/动态库（AppKit、Metal、Foundation 等）。
- [x] `hdiutil verify` 显示 DMG checksum VALID；DMG 为 ad-hoc 签名且 `codesign --verify` 通过；只读挂载确认包含 `rust-fem Pre-Post.app`、`Applications -> /Applications` 链接与卷图标。
- [x] 打包后的 `.app` 启动冒烟：`open -na dist/rust-fem Pre-Post.app` 成功启动，窗口标题 `rust-fem Pre/Post`；通过原生 Open 对话框打开 `examples/cantilever_q4/case.json`，显示 85 节点 / 64 domain elements、3D 视口网格、Mesh 面板物理组与 Material Inspector（200 GPa / 0.3 / PlaneStress）；点击工具栏 `Generate Mesh` 成功打开含 `MeshSizeMax` 与 IGES 提示的生成对话框。
- [x] 基础材料编辑与校验、网格导入/生成等已实现交互由 `cargo test --workspace` 的 egui_kittest 测试覆盖；打包 `.app` 上材料字段逐键自动化受 macOS canvas accessibility 限制未录制（手工可用）。
- [x] 打包 `.app` 功能冒烟（更新版 v0.1.0，`CFBundleVersion=20261227.113646`）：启动 `dist/rust-fem Pre-Post.app`（及 `/Applications/rust-fem Pre-Post.app`）成功，窗口标题 `rust-fem Pre/Post`；通过原生 Open 对话框打开 `examples/cantilever_q4/case.json`，加载 85 节点 / 64 域单元并显示 2D 网格与物理组。
- [x] 打包 `.app` 基础编辑与 Check/Solve：在 Material Inspector 将 Poisson ratio 从 `0.3` 改为 `0.31`，结果清除并显示 `No Analysis Result` / `Model changed — re-run Solve`；点击 `Check Model` 显示 `Check passed`；点击 `Solve` 在后台完成并显示 `Analysis Result ready`、`Solve succeeded: max displacement norm 1.312176e-3 m`。
- [x] 打包 `.app` 结果显示与节点探针：Results 视图显示变形云图、色标 legend（Displacement Magnitude [m]，max `1.312176e-3 m`）与 Analysis Report；点击 `Max node: 1 (0-based)` 高亮变形后节点并显示 Node 1 探针（坐标、位移分量/幅值、Nodal von Mises、反力、当前字段值）；Results 视图适配 `Selection: Results`。
- [x] 打包 `.app` Gmsh 缺失提示：使用 `RUST_FEM_GMSH=/nonexistent/gmsh` 重新启动应用并打开临时工程副本，Generate Mesh 选择 `.geo` 并确认覆盖后，诊断显示 `[ERROR] gmsh GMSH_NOT_FOUND: Mesh generation failed: Gmsh CLI not found. Install Gmsh (>= 4.0) with brew install gmsh ... or set RUST_FEM_GMSH ...`，原网格保留；应用包内仍无 Gmsh。

### 实际产物记录（v0.1.0）

- App：`dist/rust-fem Pre-Post.app`（`Contents/MacOS/rust-fem-gui` 15,238,272 bytes；已同步安装到 `/Applications/rust-fem Pre-Post.app`）
- 本地 DMG：`dist/rust-fem Pre-Post_0.1.0_aarch64.dmg`（5,979,711 bytes）
- GitHub 上传别名：`dist/rust-fem-prepost_0.1.0_aarch64.dmg`（与本地 DMG 同一 SHA-256）与 `dist/rust-fem-prepost_0.1.0_aarch64.dmg.sha256`；本地 `shasum -a 256 -c` 通过与 `hdiutil verify` VALID。
- 更新版 SHA-256：`0d62e6860c250c6133566ef08a011a06d473eb5a5ce579ffc2583ac9df80b406`（`CFBundleVersion=20261227.113646`；GitHub Release v0.1.0 已替换为同名校验资产）
- GitHub Release：`https://github.com/binbinao/rust-fem/releases/tag/v0.1.0` 资产 `rust-fem-prepost_0.1.0_aarch64.dmg`（5,979,711 bytes）与 `.sha256` 已上传；下载复核 `shasum -a 256 -c` 通过。
- 上一版 v0.1.0 GitHub Release 资产 SHA-256：`b60cbed62fb258c38b2927425237ce9a40794788eada23689184558206da7934`（历史记录）
- 验证环境：macOS 27.3 arm64，`cargo-packager 0.11.8`，Gmsh 5.0.0-git。

### 实际产物记录（v0.2.0）

- 版本：`0.2.0`（根 crate 与 `rust-fem-gui` 对齐；`CFBundleShortVersionString=0.2.0`、`CFBundleVersion=20261227.115351`）
- App：`dist/rust-fem Pre-Post.app`（`Contents/MacOS/rust-fem-gui` arm64，已同步安装到 `/Applications/rust-fem Pre-Post.app`）
- 本地 DMG：`dist/rust-fem Pre-Post_0.2.0_aarch64.dmg`（5,979,432 bytes）
- GitHub 上传别名：`dist/rust-fem-prepost_0.2.0_aarch64.dmg` 与 `dist/rust-fem-prepost_0.2.0_aarch64.dmg.sha256`
- SHA-256：`ae816156bf51451d0bde5924aec2da9f102d64d7033d7bc5985ab36502398b1a`
- 验证：`cargo packager --release -p rust-fem-gui` 成功；`lipo -info` arm64；`codesign --verify --deep --strict` 通过；`plutil` 核对版本/最低系统 macOS 11.0/图标/Bundle ID；`hdiutil verify` checksum VALID；`shasum -a 256 -c` OK；`open -na` 启动成功（窗口标题 `rust-fem Pre/Post`，AX 读取已启动）。完整功能路径冒烟已在上方同一功能构建的打包 `.app` 冒烟中记录。
- GitHub Release：`https://github.com/binbinao/rust-fem/releases/tag/v0.2.0`（新版本，保留历史 `v0.1.0`）。

### 实际产物记录（v0.2.1）

- 版本：`0.2.1`（根 crate 与 `rust-fem-gui` 对齐；`CFBundleShortVersionString=0.2.1`、`CFBundleVersion=20261227.120928`）
- App：`dist/rust-fem Pre-Post.app`（`Contents/MacOS/rust-fem-gui` arm64，已同步安装到 `/Applications/rust-fem Pre-Post.app`）
- 本地 DMG：`dist/rust-fem Pre-Post_0.2.1_aarch64.dmg`（5,980,109 bytes）
- GitHub 上传别名：`dist/rust-fem-prepost_0.2.1_aarch64.dmg` 与 `dist/rust-fem-prepost_0.2.1_aarch64.dmg.sha256`
- SHA-256：`80b66c340aa9a5973e76dd38f6b759098bc7d7c8af6db64cef0bd95f8b46fd8a`
- 验证：`cargo packager --release -p rust-fem-gui` 成功；`lipo -info` arm64；`codesign --verify --deep --strict` 通过；`plutil` 核对版本/最低系统 macOS 11.0/图标/Bundle ID；`hdiutil verify` checksum VALID；`shasum -a 256 -c` OK；`open -na` 启动成功（窗口标题 `rust-fem Pre/Post`）。
- GitHub Release：`https://github.com/binbinao/rust-fem/releases/tag/v0.2.1`（新补丁版本，保留历史 `v0.2.0` / `v0.1.0`）。
