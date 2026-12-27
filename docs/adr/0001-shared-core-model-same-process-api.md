# 桌面前端共享 core 领域模型并同进程调用求解 API

`rust-fem` 已有纯 Rust 求解库与单工况 `CaseConfig`，桌面 GUI 需要实时校验与直接展示位移/应力结果。我们决定直接复用 core 的 `Mesh` 与 `CaseConfig`（补齐 `Serialize` 等）作为 GUI 领域模型的唯一事实源，并在 core 提供与文件 IO 解耦的纯 `solve` / `validate` API 供 GUI 同进程调用；UI 交互状态留在应用层。这样避免第二套平行模型与临时文件往返，让 GUI、CLI 与校验共享同一套规则。

## Considered Options

- 独立 GUI 文档模型 + 双向转换到 `CaseConfig`：能承载更多 UI 语义，但首版增加重复模型与转换漂移。
- GUI 通过 CLI 子进程 + `case.json` 求解：隔离性好，但校验与结果需落盘解析，不适合实时反馈。
