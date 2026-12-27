# GUI 自动化测试与视觉验证策略

Type: grilling
Status: resolved
Blocked by: 06, 10

## Question

基于 [GUI 技术栈、3D 视口与应用架构定案](./06-gui-architecture.md)（`eframe`/`egui 0.38`、`egui_wgpu`、`egui_kittest`；`app`/`ui`/`viewport`/`gmsh`/`jobs`/`project_io` 模块边界）与 [主界面布局与核心交互形态原型](./10-ui-prototype.md)（选定的 Classic CAE 四区布局），定案首版 GUI 自动化测试与视觉验证策略：

- **测试分层与覆盖边界**：哪些逻辑用纯单元测试（如 viewport 纯映射/拾取数据、`project_io` 路径与持久化、`jobs` 状态机、`gmsh` 错误分类），哪些用 `egui_kittest`（树/表单/诊断/状态流/快捷键/dirty 提示等交互），哪些必须由真实窗口 + wgpu 冒烟（启动、3D 绘制、拾取、`rfd` 文件对话框等不可自动化边界）覆盖。
- **`egui_kittest` harness 组织**：无 GPU 的 `Harness` 与 wgpu snapshot 各自覆盖什么；测试用样例 mesh / `case.json` / 临时目录 / 假 Gmsh 脚本如何注入；与 ticket 08 的结果映射单测、VTU/JSON 交叉校验如何分工。
- **视觉/截图回归**：是否把 wgpu 截图对比作为首版硬门禁，截图基准/容差/更新流程，跨机器字体/GPU/抗锯齿差异如何避免脆弱；人工视觉检查与 `docs/user-testing-guide.md` 冒烟清单如何配合。
- **自动化门禁与命令**：本地/未来 CI 必跑命令与失败条件（`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`、GUI 测试、真实 app smoke）；在无 git remote / 无 CI 的当前状态下哪些是本地要求；何时对打包后的 `.app` 做冒烟。
- **外部依赖处理**：Gmsh 子进程（真实 CLI 可用时 vs fake executable 脚本 vs 跳过）、`rfd` 对话框、后台求解线程的确定性等待与超时策略。

产出：决策记录写入该 ticket 的 `## Answer`；被确认的领域术语更新到 `GLOSSARY.md`；不可逆决策按 ADR 标准写入 `docs/adr/`。

## Answer

### 测试分层与硬门禁
| 层级 | 内容 | 是否默认门禁 |
| --- | --- | --- |
| **L1** 纯单元/组件测试 | 不依赖窗口/GPU：viewport 投影与拾取数学、`project_io` 路径/序列化、`jobs` 状态机与线程通道、`gmsh` 错误分类（fake CLI 脚本）、解析器（checked-in 2.2 `.msh` fixtures） | **是**（`cargo test --workspace`） |
| **L2** 无 GPU `egui_kittest` | `Harness::new_ui_state`：树选择、Material/BC/Load 表单编辑、编辑后 stale 流程、Check/Solve 状态机（注入确定性 job runner）、诊断列表、dirty/确认对话框、快捷键与菜单 | **是**（`cargo test --workspace`） |
| **L3** wgpu 快照与真实窗口 | 组件级 wgpu 截图快照 + 真实窗口视觉/交互检查 | 否（feature / `#[ignore]` / 本地按需） |
| **L4** 打包 `.app` | 分发前启动与端到端冒烟 | 分发构建前必做 |

### `egui_kittest` 覆盖与测试注入
- 以无 GPU `Harness::new_ui_state` 为主力，断言 `AppState` 命令结果与 UI 的可访问性/状态文本；不驱动真实 `rfd` 文件对话框与真实 wgpu 渲染；文件路径通过不弹框的命令/路径参数入口传入。
- 后台任务使用可注入的确定性 job runner（或手动泵 channel）推进；UI 测试中不使用 `sleep` 轮询；真实线程/取消行为在 `jobs` 的 L1 单元测试用 barrier/`recv` 超时验证。
- 求解数值正确性继续由 core 测试与 Python cross-oracle 覆盖；GUI 只测调用与状态流转。
- 样例数据复用 `examples/cantilever_q4` 与 `tests/fixtures`（只读复制到临时目录），不重复提交大 mesh；临时目录/DTO 路径管理集中在测试 helper；测试不联网。

### 视觉/截图回归与人工检查
- 首版**不把 wgpu 截图对比作为默认/硬门禁**；本地验证 `egui_kittest` 的 `wgpu`+`snapshot` 可用后，仅保留少量稳定、**组件级**快照（如 3D 视口着色/色标图例；固定逻辑尺寸、固定测试字体、固定数据、macOS arm64 GPU 环境），放在 cargo feature 或 `#[ignore]` 后按需运行；不截图易受系统字体/原生对话框影响的整窗。
- 快照基准放 `crates/rust-fem-gui/tests/snapshots/`，提供显式更新方式（如 `UPDATE_SNAPSHOTS=1`），变更说明中要求审查截图差异。
- 视觉回归以发布前人工检查清单为主：增补 `docs/user-testing-guide.md` 的 GUI 章节，覆盖 Classic CAE 四区布局、树/Inspector/诊断/Modal 状态、云图/图例/变形/探针、无 Gmsh 时的安装引导。

### 外部依赖测试策略
- **Gmsh**：发现/版本缺失/非零退出/取消等用 fake executable 脚本覆盖（不依赖本机 Gmsh；Unix 失败路径测试标 `cfg(unix)`）；真实 `gmsh` 端到端生成/转换测试用 `#[ignore]` 或环境变量/feature 显式开启（默认不跑；macOS 本地/发布前必跑）；解析器测试用 checked-in 2.2 `.msh` fixtures。
- **`rfd`**：原生文件对话框不做自动化，仅人工冒烟；相关业务逻辑通过不弹框的路径输入入口测试。
- **真实求解**：GUI 测试注入 fake job runner；另保留一条显式/发布前快速 smoke，用真实 `LinearStaticAnalysis::solve`（小夹具）打通“导入/打开 → 求解 → `AnalysisResult` → 视图状态”端到端链路，不重复验证数值收敛。

### 门禁命令、默认 `cargo test` 与 `.app` 冒烟
- 本地/未来 CI 必跑：`cargo fmt --all -- --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test --workspace`（默认包含 core 测试与 GUI 的 L1/L2；不要求 GPU 或 Gmsh；默认 `cargo test` 不得因本机无 Gmsh/无 GPU 而失败）。
- 涉及 core 载荷/组装/本构/单元改动时仍执行既有 Python cross-oracle（项目规则）；纯 GUI 改动不额外强制 oracle。
- L3 视觉快照与真实 Gmsh 端到端测试通过 feature/`#[ignore]`/环境变量按需运行；当前无 CI/remote，由本地在 GUI 改动与发布前执行。
- 打包后 `.app` 冒烟在每次内部/公开分发构建前执行（启动、打开示例、基础编辑、Check/Solve、结果视图、Gmsh 缺失提示）；发布检查清单写入 `docs/`，与 ticket 11 发布门禁合并。

### 备注
- 本轮无新增领域术语，不新增 ADR（测试策略不构成不可逆架构决策）。
- 本 map 仅记录决策与需求；`docs/user-testing-guide.md` 的 GUI 章节、发布检查清单与测试代码由后续实现阶段落地。
