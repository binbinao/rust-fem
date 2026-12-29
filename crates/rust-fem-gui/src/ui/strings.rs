//! Centralized Chinese-first UI copy for the Pre/Post Processor.
//!
//! All visible labels, tooltips, modal copy, status/error text and diagnostics
//! live here so future localization has one seam. Canonical English domain
//! terms from `GLOSSARY.md` (`Analysis Case`, `Mesh`, `Material`,
//! `Boundary Conditions`, `Loads`, `Dirichlet`, `Surface Traction`,
//! `Nodal Force`, `Body Force`, `Check Model`, `Solve`, `Results`,
//! `Analysis Report`, `Node Probe`, etc.) are preserved verbatim.
//! No runtime i18n framework is used in Phase 5.

pub const APP_BRAND: &str = "rust-fem Pre-Post";
pub const CANCEL: &str = "取消";
pub const SAVE: &str = "保存";
pub const DISCARD: &str = "放弃";
pub const OVERWRITE: &str = "覆盖";
pub const CLEAR: &str = "清除";
pub const START: &str = "开始";
pub const CONFIRM_DELETE: &str = "确认删除";
pub const CONFIRM_DELETE_TITLE: &str = "删除确认";

// Canonical domain terms kept in English.
pub const MESH: &str = "Mesh";
pub const MATERIAL: &str = "Material";
pub const BOUNDARY_CONDITIONS: &str = "Boundary Conditions";
pub const LOADS: &str = "Loads";
pub const BODY_FORCE: &str = "Body Force";
pub const CHECK_MODEL: &str = "Check Model";
pub const SOLVE: &str = "Solve";
pub const RESULTS: &str = "Results";
pub const NODE_PROBE: &str = "Node Probe";
pub const PHYSICAL_GROUP: &str = "Physical Group";
pub const PHYSICAL_GROUPS: &str = "Physical Groups";
pub const VALIDATION_SUMMARY: &str = "校验摘要";

// Menus / global actions.
pub const MENU_FILE: &str = "文件";
pub const MENU_ANALYSIS: &str = "分析";
pub const MENU_HELP: &str = "帮助";
pub const NEW_ANALYSIS_CASE: &str = "新建 Analysis Case";
pub const OPEN_ANALYSIS_CASE: &str = "打开 Analysis Case";
pub const OPEN_ANALYSIS_CASE_MENU: &str = "打开 Analysis Case…";
pub const IMPORT_MESH_MENU: &str = "导入 Mesh…";
pub const GENERATE_MESH_MENU: &str = "生成 Mesh…";
pub const SAVE_MENU: &str = "保存";
pub const SAVE_AS_MENU: &str = "另存为";
pub const QUIT_MENU: &str = "退出";
pub const ABOUT_APP: &str = "rust-fem Pre/Post Processor";
pub const HINT_WAIT_SOLVE: &str = "请等待 Solve 完成";
pub const HINT_SAVE_REQUIRES: &str = "保存需要已加载的 Mesh 与有效的 Material";
pub const HINT_VALIDATE_MODEL: &str = "运行完整静态模型校验";
pub const HINT_VALIDATE_AND_SOLVE: &str = "校验后在后台运行 Solve";
pub const HINT_OPEN_CASE_BEFORE_IMPORT_MESH: &str = "请先打开或新建 Analysis Case，再导入 Mesh";
pub const HINT_OPEN_CASE_BEFORE_GENERATE_MESH: &str = "请先打开或新建 Analysis Case，再生成 Mesh";
pub const HINT_WAIT_MESH_OPERATION: &str = "请等待当前 Mesh 操作完成";

// Start Screen and Start Screen modals.
pub const START_SCREEN_TITLE: &str = "Start Screen";
pub const START_ACTIONS_SECTION: &str = "快速开始";
pub const START_SCREEN_SUBTITLE: &str =
    "新建或打开 Analysis Case，或从内置示例、CAD / Mesh 输入开始。";
pub const NEW_ANALYSIS_CASE_HINT: &str = "创建新的 Analysis Case 草稿";
pub const OPEN_ANALYSIS_CASE_HINT: &str = "打开现有 case.json";
pub const OPEN_EXAMPLE: &str = "打开示例";
pub const OPEN_EXAMPLE_HINT: &str = "复制内置 Bundled Example 后打开";
pub const START_FROM_CAD_MESH: &str = "从 CAD / Mesh 开始…";
pub const START_FROM_CAD_MESH_HINT: &str = "选择 case 路径与 CAD 几何或 .msh 输入";
pub const RECENT_SECTION: &str = "最近案例 (Recent Cases)";
pub const CLEAR_RECENT: &str = "清除最近案例";
pub const CLEAR_RECENT_DISABLED_HINT: &str = "没有可清除的最近案例";
pub const NO_RECENT_CASES: &str = "暂无最近案例";
pub fn open_recent_tooltip(path: &str) -> String {
    format!("打开 {path}")
}
pub const GMSH_SECTION: &str = "Gmsh 外部前提";
pub const GMSH_NON_BLOCKING_NOTE: &str = "Gmsh 状态仅供提示，不阻塞 Start Screen 中的其他入口。";
pub fn start_screen_footer(version: &str) -> String {
    format!("rust-fem Pre/Post Processor v{version} · 帮助请参阅 README 与示例操作说明")
}
pub const OPEN_EXAMPLE_HINT_TEXT: &str = "选择一个 Bundled Example。示例会先复制到 ~/Documents/rust-fem/examples/<name> 再打开，应用内置资源不会被修改。";
pub const EXAMPLE_CONFLICT_TITLE: &str = "示例目录已存在";
pub const OPEN_EXISTING: &str = "打开已有副本";
pub const COPY_FRESH: &str = "重新复制";
pub const EXAMPLE_RESOURCE_MISSING_HINT: &str = "Bundled Example 资源缺失";
pub fn example_conflict_description(name: &str) -> String {
    format!("Bundled Example '{name}' 的目标目录已存在：")
}
pub const EXAMPLE_CONFLICT_ACTION_HINT: &str =
    "选择“打开已有副本”使用现有目录；“重新复制”会用内置示例覆盖；“取消”返回。";
pub const START_CAD_MESH_PATH_LABEL: &str = "新 Analysis Case 路径 (case.json)";
pub const START_CAD_MESH_PATH_HINT: &str = "例如 ~/Documents/rust-fem/my_case/case.json";
pub const START_CAD_MESH_INPUT_LABEL: &str = "输入文件 (.stp/.step/.brep/.geo/.msh)";
pub const START_CAD_MESH_INPUT_HINT: &str = "例如 ~/geometry/plate.stp 或 ~/mesh/plate.msh";
pub const START_CAD_MESH_SIZE_LABEL: &str = "MeshSizeMax (可选，留空自动)";
pub const START_CAD_MESH_SIZE_HINT: &str = "留空 = Gmsh 自动";
pub const START_CAD_MESH_MESH_SKIP_SIZE: &str = "导入 .msh 时跳过 MeshSizeMax";
pub const START_CAD_MESH_BROWSE_CASE: &str = "选择 case.json…";
pub const START_CAD_MESH_BROWSE_INPUT: &str = "选择输入文件…";
pub const START_CAD_MESH_CANCEL: &str = "取消";
pub const START_CAD_MESH_STEP_CASE: &str = "1. 选择新 Analysis Case 的 case.json 保存路径";
pub const START_CAD_MESH_STEP_INPUT: &str = "2. 选择 CAD 几何或 .msh 输入文件";
pub const START_CAD_MESH_STEP_SIZE: &str = "3. 可选：设置全局 MeshSizeMax（仅 CAD 输入）";
pub const START_CAD_MESH_FORMAT_CAD: &str =
    "输入格式: CAD (.stp/.step/.brep/.geo) — 通过 Gmsh 生成 Mesh";
pub const START_CAD_MESH_FORMAT_MESH: &str = "输入格式: Mesh (.msh) — 导入 Mesh";
pub const START_CAD_MESH_FORMAT_AUTO: &str =
    "输入格式: 根据扩展名自动识别（.stp/.step/.brep/.geo/.msh）";

// File dialog filters.
pub const FILTER_ANALYSIS_CASE: &str = "Analysis Case";
pub const FILTER_CAD_MESH_INPUT: &str = "CAD / Mesh 输入 (STEP/STP, BREP, GEO, MSH)";
pub const FILTER_GMSH_GEOMETRY: &str = "Gmsh 几何 (STEP/STP, BREP, GEO)";
pub const FILTER_GMSH_MESH: &str = "Gmsh Mesh";

// App Bar, Workflow Stepper and Step actions.
pub const SAVED: &str = "已保存";
pub const UNSAVED: &str = "未保存";
pub const NO_ANALYSIS_CASE: &str = "未打开 Analysis Case";
pub fn app_identity(name: &str) -> String {
    format!("Analysis Case: {name}")
}
pub fn workflow_step_accessible(step: &str) -> String {
    format!("流程步骤 {step}")
}
pub fn workflow_status_accessible(step: &str, status: &str) -> String {
    format!("{step}: {status}")
}
pub fn workflow_step_tooltip(step: &str, status: &str, blocker: Option<&str>) -> String {
    match blocker {
        Some(blocker) => format!("{step}: {status} — {blocker}"),
        None => format!("{step}: {status}"),
    }
}
pub fn workflow_step_heading(step: &str) -> String {
    format!("{step} 步骤")
}
pub fn theme_button_label(theme: &str) -> String {
    format!("主题: {theme}")
}
pub const THEME_TOGGLE_HOVER: &str = "切换主题: 深色 → 浅色 → 跟随系统";
pub const THEME_DARK: &str = "深色";
pub const THEME_LIGHT: &str = "浅色";
pub const THEME_SYSTEM: &str = "跟随系统";
pub fn solve_progress(stage: Option<&str>) -> String {
    match stage {
        Some(stage) => format!("Solve: {stage}"),
        None => "Solve: 运行中".to_string(),
    }
}
pub fn mesh_progress(stage: Option<&str>) -> String {
    match stage {
        Some(stage) => format!("Mesh: {stage}"),
        None => "Mesh: 加载中".to_string(),
    }
}
pub const CANCEL_LOAD: &str = "取消加载";
pub const CANCEL_IMPORT: &str = "取消导入";
pub const CANCEL_GENERATE: &str = "取消生成";
pub const CANCELLING_MESH_LOAD: &str = "正在取消 Mesh 加载…";
pub const CANCELLING_MESH_IMPORT: &str = "正在取消 Mesh 导入…";
pub const CANCELLING_MESH_GENERATION: &str = "正在取消 Mesh 生成…";
pub const LOADING_MESH: &str = "正在加载 Mesh…";
pub const MESH_LOADING_SHORT: &str = "Mesh 加载中…";
pub const IMPORTING_MESH: &str = "正在导入 Mesh…";
pub const GENERATING_MESH: &str = "正在生成 Mesh…";
pub const SOLVING: &str = "正在求解…";
pub const OPERATION_IMPORT: &str = "导入";
pub const OPERATION_GENERATE: &str = "生成";
pub fn mesh_job_progress_label(operation: &str, stage: &str) -> String {
    format!("Mesh {operation}: {stage}")
}
pub const GENERATE_MESH: &str = "生成 Mesh";
pub const IMPORT_MESH: &str = "导入 Mesh";
pub const RESULTS_STEP_HINT: &str = "请在 Inspector 中查看 Analysis Result。";

// Workflow Step statuses and Step Blockers.
pub const STATUS_PENDING: &str = "待处理";
pub const STATUS_ACTIVE: &str = "当前";
pub const STATUS_READY: &str = "就绪";
pub const STATUS_RUNNING: &str = "运行中";
pub const STATUS_COMPLETE: &str = "已完成";
pub const STATUS_BLOCKED: &str = "已阻塞";
pub const STATUS_STALE: &str = "已过期";
pub const BLOCKER_NO_PROJECT: &str = "请先打开或新建 Analysis Case";
pub const BLOCKER_MESH_MISSING: &str = "请先加载或生成 Mesh";
pub const BLOCKER_MESH_RUNNING: &str = "请等待当前 Mesh 操作完成";
pub const BLOCKER_SOLVE_RUNNING: &str = "正在求解…";
pub const BLOCKER_MATERIAL_UNDEFINED: &str = "请先定义 Material，再运行 Check Model / Solve";
pub const BLOCKER_MATERIAL_INVALID: &str = "请先修正 Material 错误，再运行 Check Model / Solve";
pub const BLOCKER_BC_INPUT: &str = "请先修正 Boundary Conditions/Loads 输入错误";
pub const BLOCKER_RESULT_STALE: &str = "Analysis Result 已过期 — 请重新运行 Solve";
pub const BLOCKER_RESULT_MISSING: &str = "请运行 Solve 生成 Analysis Result";
pub fn blocker_validation_failed(issues: usize, first_message: &str) -> String {
    format!("Check Model 未通过 — {issues} 个校验问题: {first_message}")
}
pub const ACTION_OPEN_ANALYSIS_CASE: &str = "选择 Analysis Case…";
pub const ACTION_GO_TO_MESH: &str = "前往 Mesh";
pub const ACTION_EDIT_MATERIAL: &str = "编辑 Material";
pub const ACTION_FIX_INPUTS: &str = "修正输入";
pub const ACTION_FIX_VALIDATION_ISSUE: &str = "修复校验问题";
pub const ACTION_VIEW_SOLVE: &str = "查看 Solve";
pub const ACTION_VIEW_MESH_PROGRESS: &str = "查看 Mesh 进度";
pub const ACTION_VIEW_SOLVE_PROGRESS: &str = "查看 Solve 进度";
pub const ACTION_RERUN_SOLVE: &str = "重新 Solve";
pub const ACTION_GO_TO_SOLVE: &str = "前往 Solve";

// Semantic tone labels (non-color status cues).
pub const TONE_INFO: &str = "信息";
pub const TONE_SUCCESS: &str = "成功";
pub const TONE_WARNING: &str = "警告";
pub const TONE_ERROR: &str = "错误";

// Model Outline.
pub const MODEL_OUTLINE: &str = "Model Outline";
pub const EXPAND_MODEL_OUTLINE: &str = "展开 Model Outline";
pub const COLLAPSE_MODEL_OUTLINE: &str = "折叠 Model Outline";
pub fn outline_stage_accessible(title: &str) -> String {
    format!("{title} 阶段")
}
pub fn physical_dimension_title(dimension: usize) -> String {
    let name = match dimension {
        0 => "点",
        1 => "曲线",
        2 => "曲面",
        3 => "体",
        _ => "组",
    };
    format!("{name} (dim {dimension})")
}
pub const NO_ANALYSIS_CASE_OPEN: &str = "未打开 Analysis Case";
pub fn outline_nodes(count: usize) -> String {
    format!("节点: {count}")
}
pub fn outline_domain_elements(count: usize) -> String {
    format!("域单元: {count}")
}
pub const FILTER_PHYSICAL_GROUPS: &str = "筛选 Physical Groups";
pub const FILTER_PHYSICAL_GROUPS_HINT: &str = "名称/描述/dim/tag";
pub const NO_PHYSICAL_GROUPS: &str = "暂无 Physical Groups";
pub const NO_MATCHING_PHYSICAL_GROUPS: &str = "无匹配的 Physical Groups";
pub fn physical_group_unavailable(label: &str) -> String {
    format!("{label} (不可用)")
}
pub fn pick_dimension_hint(dimension: usize) -> String {
    format!("当前视口拾取模式仅支持 dim {dimension} 边界组")
}
pub const NO_MESH_LOADED: &str = "未加载 Mesh";
pub const MATERIAL_UNDEFINED: &str = "Material 未定义";
pub const MATERIAL_INVALID: &str = "Material 无效";
pub const ADD_DIRICHLET: &str = "+ Dirichlet";
pub const ADD_SURFACE_TRACTION: &str = "+ Surface Traction";
pub const ADD_NODAL_FORCE: &str = "+ Nodal Force";
pub const HINT_LOAD_MESH_BEFORE_BC: &str = "请先加载 Mesh，再编辑 Boundary Conditions";
pub const HINT_LOAD_MESH_BEFORE_LOADS: &str = "请先加载 Mesh，再编辑 Loads";
pub const NO_BOUNDARY_CONDITIONS: &str = "暂无 Boundary Conditions";
pub const MATERIAL_UNDEFINED_BLOCKED: &str = "Material 未定义 — Check Model / Solve 已阻塞";
pub const MATERIAL_INVALID_BLOCKED: &str = "Material 无效 — Check Model / Solve 已阻塞";
pub const CHECK_PASSED: &str = "Check Model 通过";
pub fn validation_issues_outline(count: usize) -> String {
    format!("校验: {count} 个问题")
}
pub const READY_FOR_ANALYSIS: &str = "可开始分析流程";
pub const NO_ANALYSIS_RESULT: &str = "暂无 Analysis Result";
pub const ANALYSIS_RESULT_READY: &str = "Analysis Result 已就绪";
pub const RESULT_STALE_HINT: &str = "模型已更改 — 请重新 Solve";
pub const RESULT_RUN_HINT: &str = "请运行 Check Model / Solve";
pub fn validation_issue_badge(count: usize) -> String {
    format!("{count} 个校验问题")
}

// Inspector shell and shared fields.
pub const INSPECTOR: &str = "Inspector";
pub const EXPAND_INSPECTOR: &str = "展开 Inspector";
pub const COLLAPSE_INSPECTOR: &str = "折叠 Inspector";
pub const OPEN_CASE_TO_BEGIN: &str = "请打开或新建 Analysis Case 开始。";
pub fn inspector_heading_accessible(text: &str) -> String {
    format!("{text} Inspector")
}
pub fn inspector_section_accessible(text: &str) -> String {
    format!("{text} 分区")
}
pub const SUMMARY_SECTION: &str = "摘要";
pub fn case_path_label(path: &str) -> String {
    format!("Case 路径: {path}")
}
pub fn mesh_path_label(path: &str) -> String {
    format!("Mesh 路径: {path}")
}
pub fn dimension_label(dimension: usize) -> String {
    format!("维度: {dimension}")
}
pub fn mesh_dimension_label(dimension: usize) -> String {
    format!("Mesh 维度: {dimension}D")
}
pub const TAG_LABEL: &str = "Tag";
pub fn mesh_dimension_d_label(dimension: usize) -> String {
    format!("维度: {dimension}D")
}
pub fn nodes_label(count: usize) -> String {
    format!("节点: {count}")
}
pub fn domain_elements_label(count: usize) -> String {
    format!("域单元: {count}")
}
pub fn cells_label(count: usize) -> String {
    format!("拓扑单元: {count}")
}
pub fn bounding_box_diagonal_label(value: f64) -> String {
    format!("包围盒对角线: {value:.6} m")
}
pub fn max_element_size_label(value: f64) -> String {
    format!("最大单元尺寸: {value:.6} m")
}
pub const SI_UNITS_NOTE: &str = "假定使用一致的 SI 单位（米）。";
pub fn physical_groups_count_label(count: usize) -> String {
    format!("Physical Groups: {count}")
}
pub fn physical_group_detail_line(dimension: usize, tag: i32, detail: &str) -> String {
    format!("  dim {dimension} tag {tag} {detail}")
}
pub const PHYSICAL_GROUP_UNAVAILABLE: &str = "Physical Group 不可用";
pub fn physical_group_name_label(name: &str) -> String {
    format!("名称: {name}")
}
pub fn geometry_descriptor_label(descriptor: &str) -> String {
    format!("Geometry Descriptor: {descriptor}")
}
pub const NODE_HEADING: &str = "节点";
pub const NODE_UNAVAILABLE: &str = "节点不可用";
pub fn node_index_label(index: usize) -> String {
    format!("节点索引 (0-based): {index}")
}
pub const COORDINATES_GLOBAL: &str = "坐标（全局）:";

// Material inspector.
pub const MESH_DIMENSION_NOT_LOADED: &str = "Mesh 维度: 未加载（请先加载 Mesh 再编辑 Material）";
pub const MATERIAL_UNDEFINED_HELP: &str = "Material 未定义 — 请输入杨氏模量与泊松比。";
pub const MATERIAL_PROPERTIES_SECTION: &str = "Material 属性";
pub const YOUNGS_MODULUS_LABEL: &str = "杨氏模量";
pub const YOUNGS_MODULUS_HINT: &str = "例如 200000000000";
pub const POISSON_RATIO_LABEL: &str = "泊松比";
pub const POISSON_RATIO_HINT: &str = "例如 0.3";
pub const ELASTICITY_SECTION: &str = "弹性类型";
pub const ELASTICITY_KIND_LABEL: &str = "弹性模型";
pub const ELASTICITY_LOAD_MESH_FIRST: &str = "弹性类型: 请先加载 Mesh";

// Body Force inspector.
pub const BODY_FORCE_LOAD_MESH_FIRST: &str = "请先加载 Mesh，再编辑 Body Force";
pub const BODY_FORCE_HELP: &str = "全局坐标下的 Body Force 分量 (N/m³)。";
pub const MESH_2D_OUT_OF_PLANE_HIDDEN: &str = "2D Mesh：面外 z 分量已隐藏并强制为 0。";
pub fn body_force_component_label(axis: &str) -> String {
    format!("Body Force {axis}")
}
pub const BODY_FORCE_UNIT: &str = "N/m³";

// Boundary Conditions / Loads inspectors.
pub const BC_DIRICHLET_TITLE: &str = "Boundary Condition (Dirichlet)";
pub const BC_UNAVAILABLE: &str = "Boundary Condition 不可用";
pub const SURFACE_TRACTION_TITLE: &str = "Surface Traction";
pub const SURFACE_TRACTION_UNAVAILABLE: &str = "Surface Traction 不可用";
pub const NODAL_FORCE_TITLE: &str = "Nodal Force";
pub const NODAL_FORCE_UNAVAILABLE: &str = "Nodal Force 不可用";
pub const SECTION_TARGET: &str = "目标";
pub const TARGET_LABEL: &str = "目标:";
pub const TARGET_PHYSICAL_GROUP: &str = "Physical Group";
pub const TARGET_NODE: &str = "节点";
pub const GROUP_LABEL: &str = "目标 Physical Group";
pub const SELECT_PHYSICAL_GROUP: &str = "选择 Physical Group";
pub const SELECT_ELLIPSIS: &str = "选择…";
pub fn missing_reference(reference: &str) -> String {
    format!("缺失: {reference}")
}
pub const NODE_0BASED_LABEL: &str = "节点 (0-based)";
pub const NODE_HINT: &str = "例如 0";
pub const SECTION_COMPONENTS: &str = "分量";
pub const SECTION_VALUE: &str = "值";
pub const VALUE_LABEL: &str = "值";
pub const VALUE_UNIT_M: &str = "m";
pub const SECTION_TRACTION: &str = "面力";
pub const SECTION_FORCE: &str = "力分量";
pub const TRACTION_HELP: &str = "全局坐标下的 Surface Traction (N/m²)";
pub const NODAL_FORCE_HELP: &str = "全局坐标下的 Nodal Force (N)";
pub fn traction_component_label(axis: &str) -> String {
    format!("Traction {axis}")
}
pub fn force_component_label(axis: &str) -> String {
    format!("Force {axis}")
}
pub const TRACTION_UNIT: &str = "N/m²";
pub const FORCE_UNIT: &str = "N";
pub const HINT_ZERO: &str = "0";
pub fn confirm_delete_message(object: &str) -> String {
    format!("确定删除此 {object}？此操作无法撤销。")
}
pub const DELETE_BOUNDARY_CONDITION: &str = "删除 Boundary Condition";
pub const DELETE_SURFACE_TRACTION: &str = "删除 Surface Traction";
pub const DELETE_NODAL_FORCE: &str = "删除 Nodal Force";
pub const PICK_FROM_VIEWPORT: &str = "从视口拾取";
pub fn pick_hover_hint(dimension: usize) -> String {
    format!("在视口点击 dim {dimension} 兼容边界 Physical Group 以设置目标组")
}
pub const PICK_DISABLED_HINT: &str = "当前 Mesh 没有维度兼容的边界 Physical Group";
pub const PICK_ACTIVE_HINT: &str = "拾取中：在视口点击兼容边界，Esc 取消";

// Solve inspector.
pub const SOLVE_STATUS_HEADING: &str = "Solve 状态";
pub const CHECK_MODEL_PASSED: &str = "Check Model：通过";
pub fn check_model_issues(count: usize) -> String {
    format!("Check Model：{count} 个问题")
}
pub const CHECK_MODEL_NOT_RUN: &str = "Check Model：未运行";
pub const WORKFLOW_STEPS_SECTION: &str = "Workflow 步骤";
pub fn workflow_step_status_line(step: &str, status: &str) -> String {
    format!("{step} 步骤: {status}")
}

// Results workspace.
pub const RESULT_FIELD_DISPLACEMENT_MAGNITUDE: &str = "位移幅值";
pub const RESULT_FIELD_UX: &str = "Ux";
pub const RESULT_FIELD_UY: &str = "Uy";
pub const RESULT_FIELD_UZ: &str = "Uz";
pub const RESULT_FIELD_NODAL_VON_MISES: &str = "Nodal von Mises";
pub const SCALE_MODE_TRUE: &str = "真实 (1.0)";
pub const SCALE_MODE_AUTO: &str = "自动";
pub const SCALE_MODE_CUSTOM: &str = "自定义";
pub const RANGE_MODE_AUTO: &str = "自动";
pub const RANGE_MODE_MANUAL: &str = "手动";
pub const RESULTS_SECTION_DISPLAY: &str = "显示";
pub const RESULTS_SECTION_PROBE: &str = "探针";
pub const RESULTS_SECTION_REPORT: &str = "Analysis Report";
pub const RESULT_FIELD_LABEL: &str = "结果字段";
pub const DEFORMATION_LABEL: &str = "变形显示";
pub const DEFORMED: &str = "变形";
pub const UNDEFORMED: &str = "未变形";
pub const SCALE_MODE_LABEL: &str = "缩放模式";
pub const CUSTOM_SCALE_LABEL: &str = "自定义缩放";
pub const CUSTOM_SCALE_HINT: &str = "1.0";
pub fn effective_scale_label(value: Option<&str>) -> String {
    match value {
        Some(value) => format!("有效缩放: {value}"),
        None => "有效缩放: —".to_string(),
    }
}
pub const COLOR_RANGE_LABEL: &str = "颜色范围";
pub const MANUAL_MIN_LABEL: &str = "手动最小值";
pub const MANUAL_MAX_LABEL: &str = "手动最大值";
pub const MANUAL_MIN_HINT: &str = "min";
pub const MANUAL_MAX_HINT: &str = "max";
pub const RESET_AUTO: &str = "重置自动";
pub fn color_range_value(min: &str, max: &str) -> String {
    format!("颜色范围: {min} .. {max}")
}
pub fn probe_node_label(node: usize) -> String {
    format!("节点 {node} (0-based)")
}
pub const PROBE_HINT: &str = "在视口中点击节点，或使用 Min/Max 节点控件进行探测。";
pub const PROBE_COORDINATES: &str = "坐标";
pub const PROBE_DISPLACEMENT: &str = "位移";
pub const PROBE_DISPLACEMENT_MAGNITUDE: &str = "位移幅值";
pub const PROBE_NODAL_VON_MISES: &str = "Nodal von Mises";
pub const PROBE_REACTION: &str = "反力";
pub fn probe_current_field_key(field: &str) -> String {
    format!("当前字段 ({field})")
}
pub const REPORT_SOLVING_HINT: &str = "Solve 完成后可查看 Analysis Report。";
pub const REPORT_NO_RESULT: &str = "Analysis Report：暂无结果";
pub const REPORT_NODES: &str = "节点数";
pub const REPORT_DOMAIN_ELEMENTS: &str = "域单元数";
pub const REPORT_TOTAL_DOFS: &str = "总 DOFs";
pub const REPORT_FREE_DOFS: &str = "自由 DOFs";
pub const REPORT_RELATIVE_RESIDUAL: &str = "相对残差";
pub const REPORT_EQUILIBRIUM_ERROR: &str = "平衡相对误差";
pub const REPORT_MAX_DISPLACEMENT: &str = "最大位移范数";
pub const REPORT_REACTION_SUM: &str = "反力和";
pub const RESULTS_BANNER_SOLVING_TITLE: &str = "正在求解…";
pub const RESULTS_BANNER_SOLVING_FALLBACK: &str = "Solve 正在运行";
pub const RESULTS_BANNER_NO_RESULT_TITLE: &str = "暂无 Analysis Result";
pub const RESULTS_BANNER_READY_TITLE: &str = "Analysis Result 已就绪";
pub const RESULTS_BANNER_READY_MESSAGE: &str =
    "显示、探针与 Analysis Report 均反映当前 Analysis Result。";
pub fn legend_title(field: &str, unit: &str) -> String {
    format!("图例: {field} [{unit}]")
}
pub fn legend_min(value: &str, unit: &str) -> String {
    format!("Min: {value} {unit}")
}
pub fn legend_max(value: &str, unit: &str) -> String {
    format!("Max: {value} {unit}")
}
pub fn deformation_scale_legend(value: &str) -> String {
    format!("变形缩放: {value}")
}
pub fn min_node_label(node: usize) -> String {
    format!("Min 节点: {node} (0-based)")
}
pub fn max_node_label(node: usize) -> String {
    format!("Max 节点: {node} (0-based)")
}

// Diagnostics Drawer.
pub const DIAGNOSTICS_DRAWER: &str = "Diagnostics Drawer";
pub const COLLAPSE_DIAGNOSTICS_DRAWER: &str = "折叠 Diagnostics Drawer";
pub const EXPAND_DIAGNOSTICS_DRAWER: &str = "展开 Diagnostics Drawer";
pub fn diagnostic_count(total: usize) -> String {
    format!("{total} 条诊断")
}
pub const CLEAR_DIAGNOSTICS_DISABLED_HINT: &str = "没有可清除的诊断";
pub const NO_DIAGNOSTICS_YET: &str = "暂无诊断。";
pub const NO_MATCHING_DIAGNOSTICS: &str = "无匹配诊断。";
pub const JUMP_TO_TARGET_HOVER: &str = "跳转到该诊断的目标";
pub const GO_TO_TARGET: &str = "跳转到目标";
pub const GO_TO_TARGET_HOVER: &str = "聚焦该诊断的目标";
pub const DIAGNOSTIC_DETAILS: &str = "详情";
pub fn diagnostic_phase_line(phase: &str) -> String {
    format!("阶段: {phase}")
}
pub fn diagnostic_code_line(code: &str) -> String {
    format!("代码: {code}")
}
pub fn diagnostic_detail_line(detail: &str) -> String {
    format!("详情: {detail}")
}
pub fn diagnostic_message_line(message: &str) -> String {
    format!("消息: {message}")
}
pub const FILTER_ALL: &str = "全部";
pub const FILTER_ERRORS: &str = "错误";
pub const FILTER_WARNINGS: &str = "警告";
pub const FILTER_INFO: &str = "信息";
pub const SEVERITY_INFO: &str = "信息";
pub const SEVERITY_WARNING: &str = "警告";
pub const SEVERITY_ERROR: &str = "错误";

// Viewport and navigation.
pub const VIEWPORT_3D_TITLE: &str = "3D 视口";
pub const VIEWPORT_EMPTY_HINT: &str = "请打开包含 Mesh 的 Analysis Case 以在此查看。";
pub const FIT_VIEW: &str = "适配视图";
pub const FIT_VIEW_HOVER: &str = "适配视图 (F)";
pub fn mesh_dimension_badge(dimension: usize) -> String {
    format!("{dimension}D Mesh")
}
pub fn selection_summary_line(summary: &str) -> String {
    format!("选择: {summary}")
}
pub const VIEWPORT_CONTROLS_HINT: &str =
    "拖动: 旋转 · 右键/中键拖动: 平移 · 滚轮: 缩放 · F / 适配视图: 适配";
pub const VIEWPORT_CONTROLS_SHORT: &str = "拖动旋转 · 滚轮缩放 · F 适配";
pub const CANCEL_PICK: &str = "取消拾取 (Esc)";
pub fn target_pick_banner(target_label: &str, dimension: usize) -> String {
    format!(
        "[拾取中] 视口目标拾取（{target_label}）：请在视口点击 dim {dimension} 兼容边界 Physical Group；不兼容边界不可选。"
    )
}
pub const VIEWPORT_CANVAS_ACCESSIBLE: &str = "3D 视口画布";
pub fn node_selection_summary(index: usize) -> String {
    format!("节点 {index} (0-based)")
}
pub fn physical_group_selection_summary(name: &str) -> String {
    format!("Physical Group: {name}")
}
pub fn dirichlet_selection_summary(index: usize) -> String {
    format!("Boundary Condition (Dirichlet {index})")
}
pub fn surface_traction_selection_summary(index: usize) -> String {
    format!("Surface Traction ({index})")
}
pub fn nodal_force_selection_summary(index: usize) -> String {
    format!("Nodal Force ({index})")
}
pub fn node_overlay_label(index: usize) -> String {
    format!("节点 {index} (0-based)")
}
pub const FIT_BUTTON_SHORT: &str = "适配";
pub const SCALE_LABEL: &str = "比例尺";
pub fn axis_view_accessible(axis: &str) -> String {
    format!("{axis} 轴视图")
}
pub const PRESET_FRONT: &str = "前视";
pub const PRESET_TOP: &str = "顶视";
pub const PRESET_RIGHT: &str = "右视";
pub const PRESET_ISO: &str = "等轴测";
pub const PRESET_XY: &str = "XY";
pub const PRESET_FRONT_HOVER: &str = "前视图";
pub const PRESET_TOP_HOVER: &str = "顶视图";
pub const PRESET_RIGHT_HOVER: &str = "右视图";
pub const PRESET_ISO_HOVER: &str = "等轴测视图";
pub const PRESET_XY_HOVER: &str = "重置为 XY 顶视图";
pub fn preset_hover(accessible: &str, preset_label: &str) -> String {
    format!("{accessible} ({preset_label})")
}

// Modals (Generate Mesh / overwrite / unsaved changes).
pub const GENERATE_MESH_TITLE: &str = "生成 Mesh";
pub const GENERATE_MESH_DESCRIPTION: &str =
    "从 STEP/STP、BREP 或 .geo 创建 2D Tri3 或 3D Tet4 Mesh。";
pub const MESH_SIZE_MAX_LABEL: &str = "最大单元尺寸 (MeshSizeMax)";
pub const MESH_SIZE_MAX_HINT: &str = "留空则使用 Gmsh 自动";
pub const MESH_SIZE_MAX_ONLY_NOTE: &str = "仅支持全局最大单元尺寸。";
pub const IGES_UNSUPPORTED_NOTE: &str = "不支持 IGES/IGS（Gmsh/OCC 会将其作为仅曲面几何导入）。";
pub const CHOOSE_GEOMETRY_AND_GENERATE: &str = "选择几何并生成";
pub const FIX_MAX_ELEMENT_SIZE_HINT: &str = "请先修正最大单元尺寸";
pub const MESH_OVERWRITE_TITLE: &str = "Mesh 文件已存在";
pub fn mesh_overwrite_exists(name: &str) -> String {
    format!("'{name}' 已存在于 Analysis Case 目录中。")
}
pub fn mesh_overwrite_confirm(path: &str) -> String {
    format!("是否覆盖 '{path}'？")
}
pub const UNSAVED_CHANGES_TITLE: &str = "未保存的更改";
pub fn save_before_new(path: &str) -> String {
    format!("在新建 '{path}' 前保存更改？")
}
pub fn save_before_open(path: &str) -> String {
    format!("在打开 '{path}' 前保存更改？")
}
pub const SAVE_BEFORE_CLOSE: &str = "在关闭前保存更改？";

// Geometry Descriptor vocabulary.
pub const GROUP_UNNAMED: &str = "(未命名)";
pub fn group_tag_name(tag: i32) -> String {
    format!("tag {tag}")
}
pub const GROUP_MISSING: &str = "(缺失 Physical Group)";
pub const GROUP_NO_GEOMETRY_CELLS: &str = "无几何单元";
pub const SIDE_LEFT_EDGE: &str = "左侧边";
pub const SIDE_RIGHT_EDGE: &str = "右侧边";
pub const SIDE_BOTTOM_EDGE: &str = "底边";
pub const SIDE_TOP_EDGE: &str = "顶边";
pub const SIDE_LEFT_FACE: &str = "左侧面";
pub const SIDE_RIGHT_FACE: &str = "右侧面";
pub const SIDE_FRONT_FACE: &str = "前侧面";
pub const SIDE_BACK_FACE: &str = "后侧面";
pub const SIDE_BOTTOM_FACE: &str = "底面";
pub const SIDE_TOP_FACE: &str = "顶面";

// Validation / diagnostic suggestions.
pub const SUGGEST_MESH_DIMENSION: &str = "请加载或生成 2D/3D Mesh 后再运行分析。";
pub const SUGGEST_MESH_NO_DOMAIN_CELLS: &str = "请检查 Mesh 维度或重新生成 Mesh。";
pub const SUGGEST_MESH_CONNECTIVITY: &str = "请重新生成或重新导入 Mesh 以修复单元连接。";
pub const SUGGEST_MESH_NEGATIVE_JACOBIAN: &str = "请检查几何/单位或重新生成 Mesh。";
pub const SUGGEST_MESH_DUPLICATE_DOMAIN: &str = "请移除重复域单元或重新生成 Mesh。";
pub const SUGGEST_MESH_DEGENERATE_BOUNDARY: &str = "请检查边界几何或重新生成 Mesh。";
pub const SUGGEST_DIRICHLET_CONFLICT: &str = "请使重复的 Dirichlet 约束保持一致。";
pub const SUGGEST_INVALID_MATERIAL: &str = "请先修正 Material 参数再 Solve。";
pub const SUGGEST_SOLVE_CONFLICTING_CONSTRAINT: &str = "请使重复的 Dirichlet 约束保持一致。";
pub const SUGGEST_MISSING_CONSTRAINT: &str = "请添加足够的 Boundary Conditions 以约束刚体模态。";
pub const SUGGEST_SOLVER_FAILED: &str = "请检查 Material、单位、Mesh 质量与支承条件。";
pub const SUGGEST_NONLINEAR_SOLVE_FAILED: &str = "请检查非线性求解设置、加载路径与支承条件。";
pub fn format_validation_detail_duplicate(domain_index: usize, cell_id: usize) -> String {
    format!("与域索引 {domain_index} 重复（单元 id {cell_id}）")
}
pub fn format_validation_detail_conflict(existing: &str, new: &str) -> String {
    format!("现有 {existing} vs 新 {new}")
}

// Status / error builders used by AppState and forms.
pub const ERR_VALUE_NOT_NUMBER: &str = "数值必须是数字";
pub const ERR_VALUE_NOT_FINITE: &str = "数值必须为有限数";
pub const ERR_MUST_BE_NUMBER: &str = "必须是数字";
pub const ERR_MUST_BE_FINITE_NUMBER: &str = "必须是有限数字";
pub const ERR_NODE_NON_NEGATIVE_INTEGER: &str = "节点必须为非负整数";
pub const ERR_NODE_REQUIRED: &str = "节点为必填项";
pub const ERR_YOUNGS_REQUIRED: &str = "杨氏模量为必填项";
pub const ERR_YOUNGS_NUMBER: &str = "杨氏模量必须是数字";
pub fn err_youngs_positive(value: f64) -> String {
    format!("杨氏模量必须为有限正数，当前为 {value}")
}
pub const ERR_POISSON_REQUIRED: &str = "泊松比为必填项";
pub const ERR_POISSON_NUMBER: &str = "泊松比必须是数字";
pub fn err_elasticity_2d(kind: &str) -> String {
    format!("ElasticityKind {kind} 与 2D Mesh 不兼容")
}
pub fn err_elasticity_3d(kind: &str) -> String {
    format!("ElasticityKind {kind} 与 3D Mesh 不兼容")
}
pub const ERR_NO_TARGET: &str = "(未指定目标)";
pub const ERR_NO_GROUP: &str = "(未指定组)";
pub const ERR_NO_COMPONENTS: &str = "(无)";
pub const ERR_CUSTOM_SCALE_REQUIRED: &str = "自定义缩放为必填项";
pub const ERR_CUSTOM_SCALE_NUMBER: &str = "自定义缩放必须是数字";
pub const ERR_CUSTOM_SCALE_FINITE: &str = "自定义缩放必须为有限数";
pub const ERR_CUSTOM_SCALE_POSITIVE: &str = "自定义缩放必须大于 0";
pub const ERR_MANUAL_MIN_NUMBER: &str = "手动最小值必须是数字";
pub const ERR_MANUAL_MAX_NUMBER: &str = "手动最大值必须是数字";
pub const ERR_MANUAL_RANGE_FINITE: &str = "手动范围值必须为有限数";
pub const ERR_MANUAL_MIN_LESS_MAX: &str = "手动最小值必须小于最大值";
pub const ERR_MAX_SIZE_NUMBER: &str = "最大单元尺寸必须是数字";
pub const ERR_MAX_SIZE_POSITIVE: &str = "最大单元尺寸必须是有限正数";

// AppState diagnostic / rejection messages.
pub fn msg_prefs_save_failed(path: &str, error: &str) -> String {
    format!("保存偏好设置到 '{path}' 失败: {error}")
}
pub fn msg_recent_save_failed(path: &str, error: &str) -> String {
    format!("保存最近案例到 '{path}' 失败: {error}")
}
pub fn msg_recent_clear_failed(path: &str, error: &str) -> String {
    format!("清空最近案例 '{path}' 失败: {error}")
}
pub fn msg_recent_missing(path: &str) -> String {
    format!("最近 Analysis Case '{path}' 已不存在")
}
pub const MSG_EXAMPLE_BLOCKED_BY_MESH_JOB: &str = "Mesh 操作进行中，无法打开 Bundled Example";
pub fn msg_example_missing(name: &str, root: &str) -> String {
    format!("内置 Bundled Example '{name}' 在资源目录 '{root}' 中缺失")
}
pub const MSG_HOME_NOT_SET: &str = "无法解析 ~/Documents/rust-fem/examples：未设置 HOME";
pub fn msg_example_copy_failed(dest: &str, error: &str) -> String {
    format!("复制 Bundled Example 到 '{dest}' 失败: {error}")
}
pub fn msg_example_missing_case(dest: &str) -> String {
    format!("Bundled Example 副本 '{dest}' 不包含 case.json")
}
pub fn msg_example_copy_cancelled(dest: &str) -> String {
    format!("已取消复制 Bundled Example：'{dest}' 已存在")
}
pub fn msg_existing_example_missing_case(dest: &str) -> String {
    format!("已有示例目录 '{dest}' 不包含 case.json")
}
pub const MSG_START_CAD_BLOCKED_BY_MESH_JOB: &str = "Mesh 操作进行中，无法从 CAD/Mesh 开始";
pub const MSG_START_CAD_BLOCKED_BY_DIRTY: &str =
    "当前 Analysis Case 有未保存修改，无法从 CAD/Mesh 开始";
pub fn msg_start_cad_unsupported_input(path: &str) -> String {
    format!("不支持的输入 '{path}'：Start from CAD/Mesh 仅接受 .stp/.step/.brep/.geo/.msh")
}
pub const MSG_START_CAD_FAILED: &str = "Start from CAD/Mesh 失败";
pub const MSG_ANALYSIS_RESULT_WITHOUT_CASE: &str = "收到 AnalysisResult，但没有打开 Analysis Case";
pub const MSG_ANALYSIS_RESULT_WITHOUT_MESH: &str = "收到 AnalysisResult，但没有 Mesh";
pub fn msg_reject_while_solving(action: &str) -> String {
    format!("Solve 进行中，无法{action}")
}
pub const MSG_SOLVE_UNEXPECTED_OUTPUT: &str = "Solve 失败：未知的任务输出";
pub const MSG_SOLVE_FINISHED_CASE_CHANGED: &str = "Analysis Case 已变更，Solve 结果被忽略";
pub fn msg_solve_succeeded(max_displacement: f64) -> String {
    format!("Solve 成功：最大位移范数 {max_displacement:.6e} m")
}
pub fn msg_result_integrity_failed(error: &str) -> String {
    format!("AnalysisResult 完整性检查失败: {error}")
}
pub fn msg_reject_while_loading(action: &str) -> String {
    format!("Mesh 加载或操作进行中，无法{action}")
}
pub const MSG_CANNOT_IMPORT_MESH_WHILE_LOADING: &str = "Mesh 正在加载中，无法导入 Mesh";
pub const MSG_CANNOT_IMPORT_MESH_WHILE_IMPORTING: &str = "Mesh 导入进行中，无法导入 Mesh";
pub const MSG_CANNOT_IMPORT_MESH_WHILE_GENERATING: &str = "Mesh 生成进行中，无法导入 Mesh";
pub const MSG_CANNOT_IMPORT_MESH_NO_CASE: &str = "无法导入 Mesh：请先打开或新建 Analysis Case";
pub fn msg_mesh_file_missing(path: &str) -> String {
    format!("Mesh 文件 '{path}' 不存在或不是普通文件")
}
pub const MSG_CANNOT_IMPORT_NO_FILENAME: &str = "无法导入 Mesh：输入路径没有文件名";
pub const MSG_CANNOT_GENERATE_MESH_WHILE_LOADING: &str = "Mesh 正在加载中，无法生成 Mesh";
pub const MSG_CANNOT_GENERATE_MESH_WHILE_IMPORTING: &str = "Mesh 导入进行中，无法生成 Mesh";
pub const MSG_CANNOT_GENERATE_MESH_WHILE_GENERATING: &str = "Mesh 生成进行中，无法生成 Mesh";
pub const MSG_CANNOT_GENERATE_MESH_NO_CASE: &str = "无法生成 Mesh：请先打开或新建 Analysis Case";
pub fn msg_geometry_file_missing(path: &str) -> String {
    format!("几何文件 '{path}' 不存在或不是普通文件")
}
pub const MSG_MESH_GENERATION_FAILED: &str = "Mesh 生成失败";
pub const MSG_MESH_IMPORT_OPERATION: &str = "Mesh 导入";
pub const MSG_MESH_GENERATION_OPERATION: &str = "Mesh 生成";
pub fn msg_mesh_overwrite_cancelled(operation: &str, path: &str) -> String {
    format!("已取消{operation}：'{path}' 已存在")
}
pub const MSG_START_IMPORTING: &str = "正在启动 Mesh 导入…";
pub const MSG_START_GENERATING: &str = "正在启动 Mesh 生成…";
pub fn msg_importing_mesh(path: &str) -> String {
    format!("正在导入 Mesh: {path}")
}
pub fn msg_generating_mesh(path: &str) -> String {
    format!("正在从 {path} 生成 Mesh")
}
pub const MSG_CANCELLING_MESH_JOB: &str = "正在取消 Mesh 任务…";
pub fn msg_new_case_draft(path: &str) -> String {
    format!("新建 Analysis Case 草稿: {path}")
}
pub fn msg_opening_case(path: &str) -> String {
    format!("正在打开 Analysis Case: {path}")
}
pub fn msg_failed_to_load_mesh(path: &str, error: &str) -> String {
    format!("加载 Mesh '{path}' 失败: {error}")
}
pub const MSG_LOADING_MESH_STAGE: &str = "准备加载 Mesh…";
pub const MSG_START_CAD_MESH_JOB: &str = "Mesh 操作进行中，请等待完成后重试";
pub const MSG_START_CAD_DIRTY: &str = "当前 Analysis Case 有未保存修改，请先保存或处理";
pub const MSG_START_CAD_CASE_PATH_REQUIRED: &str = "请选择新 case.json 保存路径";
pub const MSG_START_CAD_INPUT_REQUIRED: &str = "请选择输入文件（.stp/.step/.brep/.geo/.msh）";
pub const MSG_START_CAD_CASE_PATH_FILE: &str = "case.json 路径需要指向一个文件";
pub const MSG_START_CAD_IMPORT_NOT_STARTED: &str = "Mesh 导入未能启动，请查看 Diagnostics Drawer";
pub const MSG_START_CAD_GENERATE_NOT_STARTED: &str = "Mesh 生成未能启动，请查看 Diagnostics Drawer";
pub fn msg_mesh_load_stage(stage: &str) -> String {
    format!("Mesh 加载阶段: {stage}")
}
pub const MSG_UNEXPECTED_MESH_LOAD_OUTPUT: &str = "内部错误：未知的 Mesh 加载任务输出";
pub fn msg_mesh_load_cancelled(path: &str) -> String {
    format!("已取消 Mesh 加载: {path}")
}
pub fn msg_opened_case(path: &str) -> String {
    format!("已打开 Analysis Case: {path}")
}
pub fn msg_mesh_loaded_from(path: &str, nodes: usize, elements: usize) -> String {
    format!("已从 {path} 加载 Mesh：{nodes} 个节点，{elements} 个域单元")
}
pub const MSG_2D_BODY_FORCE_NORMALIZED: &str = "2D Mesh：Body Force z 分量已隐藏并强制为 0";
pub const MSG_2D_LOADS_NORMALIZED: &str = "2D Mesh：面外分量已隐藏并强制为 0";
pub fn msg_mesh_job_stage(operation: &str, stage: &str) -> String {
    format!("Mesh {operation}阶段: {stage}")
}
pub fn msg_mesh_job_unexpected_output(operation: &str) -> String {
    format!("Mesh {operation}失败：未知的任务输出")
}
pub fn msg_mesh_job_cancelled(operation: &str, path: &str) -> String {
    format!("已取消 Mesh {operation}: {path}")
}
pub fn msg_mesh_job_failed_prefix(operation: &str) -> String {
    format!("Mesh {operation}失败")
}
pub fn msg_mesh_job_finished_case_closed(operation: &str) -> String {
    format!("Analysis Case 已关闭，Mesh {operation}结果被忽略")
}
pub fn msg_mesh_job_finished_case_changed(operation: &str) -> String {
    format!("Analysis Case 已变更，Mesh {operation}结果被忽略")
}
pub fn msg_converted_mesh(path: &str) -> String {
    format!("已将 Mesh '{path}' 转换为 Gmsh 2.2 ASCII")
}
pub fn msg_imported_mesh(input: &str, target: &str) -> String {
    format!("已导入 Mesh '{input}' 并保存到 {target}")
}
pub fn msg_generated_mesh(source: &str, relative: &str, target: &str) -> String {
    format!("已从 {source} 生成 Mesh（{relative}）并保存到 {target}")
}
pub fn msg_mesh_loaded_counts(nodes: usize, elements: usize) -> String {
    format!("Mesh 已加载：{nodes} 个节点 / {elements} 个单元 — 请运行 Check Model")
}
pub fn msg_solve_stage(stage: &str) -> String {
    format!("Solve 阶段: {stage}")
}
pub const STAGE_SOLVING_LINEAR_SYSTEM: &str = "正在求解线性系统…";
pub const STAGE_PREPARING_RESULT_CACHE: &str = "正在准备结果缓存…";
pub fn msg_cannot_check_model(blocker: &str) -> String {
    format!("无法 Check Model：{blocker}")
}
pub const MSG_CHECK_MODEL_VALID: &str = "Check Model：通过";
pub fn msg_check_model_issues(count: usize) -> String {
    format!("Check Model：{count} 个校验问题")
}
pub fn msg_cannot_solve(blocker: &str) -> String {
    format!("无法 Solve：{blocker}")
}
pub const MSG_CANNOT_SOLVE_INVALID_MATERIAL: &str = "无法 Solve：Material 未定义或无效";
pub const MSG_CANNOT_GENERATE_MESH_IN_PROGRESS: &str = "Mesh 操作进行中，无法生成 Mesh";
pub const MSG_CANNOT_SELECT_ELASTICITY_BEFORE_MESH: &str = "加载 Mesh 前无法选择 ElasticityKind";
pub fn msg_elasticity_incompatible(kind: &str, dim: usize) -> String {
    format!("ElasticityKind {kind} 与 {dim}D Mesh 不兼容")
}
pub const MSG_SAVE_NO_CASE: &str = "无法保存：未打开 Analysis Case";
pub const MSG_SAVE_NEEDS_MESH: &str = "无法保存：需要加载 Mesh";
pub const MSG_SAVE_WHILE_SOLVING: &str = "Solve 进行中，无法保存";
pub const MSG_SAVE_INVALID_MATERIAL: &str = "无法保存：Material 未定义或无效";
pub const MSG_SAVE_FIX_BC_ERRORS: &str = "无法保存：请先修正 Boundary Conditions/Loads 输入错误";
pub const MSG_SAVE_FIX_NONFINITE: &str =
    "无法保存：请先修正非有限的 Boundary Conditions/Loads 数值";
pub fn msg_saved_case(path: &str) -> String {
    format!("已保存 Analysis Case: {path}")
}
pub fn msg_saved_case_as(path: &str) -> String {
    format!("已另存 Analysis Case: {path}")
}
pub const ACTION_CLOSE: &str = "关闭";
pub const ACTION_OPEN_EXAMPLE: &str = "打开 Bundled Example";
pub const ACTION_START_CAD_MESH: &str = "从 CAD/Mesh 开始";
pub const ACTION_OPEN_ANOTHER_CASE: &str = "打开另一个 Analysis Case";
pub const ACTION_IMPORT_MESH: &str = "导入 Mesh";
pub const ACTION_GENERATE_MESH: &str = "生成 Mesh";
pub const ACTION_CREATE_NEW_CASE: &str = "新建 Analysis Case";
