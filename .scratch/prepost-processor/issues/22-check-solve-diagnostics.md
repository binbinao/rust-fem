# 22: Check Model / 后台 Solve / 诊断面板与结果失效状态机

**What to build:** 用户可以执行 Check Model 看到完整的结构化校验诊断，并在模型合法时执行后台 Solve；求解期间界面保持响应并禁用模型编辑，成功后得到内存 `AnalysisResult`，失败保留输入并展示诊断；任何模型输入变更都会立即清除旧结果。结果不写入 `case.json`，GUI 也不会自动写 VTU/JSON。

**Blocked by:**
- 15 — 核心纯求解 API、AnalysisResult 与 case.json 序列化
- 16 — 核心集中校验与结构化 ValidationIssue
- 17 — GUI 工作区、Classic CAE 外壳与 Analysis Case 打开/保存/Material 编辑
- 21 — Boundary Conditions 与 Loads 编辑及视口选择绑定

**Status:** ready-for-agent

验收标准：

- [ ] Check Model 调用 core `validate`，把全部 `ValidationIssue` 转为结构化 `Diagnostic`（severity、阶段 validate、稳定 code、关联实体/可操作消息），显示在底部 Diagnostics / Log 与树/列表项标记；点击诊断可跳转对应树节点/实体。
- [ ] Solve 总是先执行同一完整校验；存在 Error 时阻止求解并聚焦首条错误；通过后启动后台 `jobs` 求解（`std::thread` + channel），UI 显示 `Solving…` / 不确定进度并禁用会修改模型输入的编辑；不提供求解中途取消。
- [ ] 成功时把 `AnalysisResult` 保存在内存并使 Results 可用；失败时保留全部输入并展示结构化诊断；求解失败不保留旧结果或部分结果。
- [ ] 任何模型输入变更（Mesh 替换、Material、Boundary Conditions、Loads）立即清除旧 `AnalysisResult`，Results 显示“尚未求解/需重新求解”或 stale 遮罩；结果不持久化到 `case.json`，重新打开项目后 Results 为空。
- [ ] GUI 求解只在内存产生结果；不因 `case.json` 的 `output_vtu`/`output_json` 自动写文件；诊断区分 Gmsh 阶段、validate 阶段与 solve 阶段，不 panic。
- [ ] 测试：注入确定性 job runner 的 `egui_kittest` 无 GPU 状态机测试（校验失败阻塞、求解成功、失败、stale 清除）；`jobs` 真实线程/通道有 L1 测试（barrier/`recv` 超时，不依赖 `sleep`）；默认测试不依赖 GPU/Gmsh；fmt/clippy/test 通过。
