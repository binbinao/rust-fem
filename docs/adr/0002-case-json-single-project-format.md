# `case.json` + `.msh` 作为首版唯一项目格式

首版聚焦单工况线性弹性闭环，现有 `case.json` 已能完整描述求解输入。我们决定保持 `case.json` + 引用的 `.msh` 为唯一项目格式：Boundary Conditions/Loads 维持与 schema 1:1 的 flat 列表，整个 Analysis Case 使用单一全局 Material，不持久化 UI 状态；新增字段一律可选并 `#[serde(default)]`，未知字段忽略，保存时路径相对项目目录。这样避免在首版引入独立 GUI 项目文件或新的集合/多材料语义。

## Considered Options

- 独立 GUI 项目文件格式：可保存相机、颜色、集合名等 UI 语义，但增加双格式同步与迁移成本。
- 命名 BC/Load Set 或按物理组多材料：更接近成熟 CAE 前端，但超出当前 solver 能力并需要扩展 `case.json`。
