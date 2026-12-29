//! Visible UI strings for the Start Screen and its entry modals.
//!
//! Kept in one module for future localization; Chinese-first copy preserves
//! canonical English domain terms such as `Analysis Case`, `Mesh` and `CAD`.

pub const START_SCREEN_TITLE: &str = "Start Screen";
pub const START_SCREEN_SUBTITLE: &str =
    "新建或打开 Analysis Case，或从内置示例、CAD / Mesh 输入开始。";
pub const NEW_ANALYSIS_CASE: &str = "新建 Analysis Case";
pub const NEW_ANALYSIS_CASE_HINT: &str = "创建新的 Analysis Case 草稿";
pub const OPEN_ANALYSIS_CASE: &str = "打开 Analysis Case";
pub const OPEN_ANALYSIS_CASE_HINT: &str = "打开现有 case.json";
pub const OPEN_EXAMPLE: &str = "打开示例";
pub const OPEN_EXAMPLE_HINT: &str = "复制内置 Bundled Example 后打开";
pub const START_FROM_CAD_MESH: &str = "从 CAD / Mesh 开始…";
pub const START_FROM_CAD_MESH_HINT: &str = "选择 case 路径与 CAD 几何或 .msh 输入";

pub const RECENT_SECTION: &str = "最近案例 (Recent Cases)";
pub const CLEAR_RECENT: &str = "Clear Recent";
pub const NO_RECENT_CASES: &str = "暂无最近案例";

pub const GMSH_SECTION: &str = "Gmsh 外部前提";
pub const GMSH_NON_BLOCKING_NOTE: &str = "Gmsh 状态仅供提示，不阻塞 Start Screen 中的其他入口。";

pub const OPEN_EXAMPLE_HINT_TEXT: &str = "选择一个 Bundled Example。示例会先复制到 ~/Documents/rust-fem/examples/<name> 再打开，应用内置资源不会被修改。";
pub const EXAMPLE_CONFLICT_TITLE: &str = "示例目录已存在";
pub const OPEN_EXISTING: &str = "Open existing";
pub const COPY_FRESH: &str = "Copy fresh";
pub const CANCEL: &str = "Cancel";

pub const START_CAD_MESH_PATH_LABEL: &str = "新 Analysis Case 路径 (case.json)";
pub const START_CAD_MESH_INPUT_LABEL: &str = "输入文件 (.stp/.step/.brep/.geo/.msh)";
pub const START_CAD_MESH_SIZE_LABEL: &str = "MeshSizeMax (可选，留空自动)";
pub const START_CAD_MESH_MESH_SKIP_SIZE: &str = "导入 .msh 时跳过 MeshSizeMax";
pub const START_CAD_MESH_BROWSE_CASE: &str = "选择 case.json…";
pub const START_CAD_MESH_BROWSE_INPUT: &str = "选择输入文件…";
pub const START: &str = "开始";
pub const START_CAD_MESH_CANCEL: &str = "取消";
