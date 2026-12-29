use std::path::{Path, PathBuf};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rust_fem_gui::app::{AppState, TreeSelection};
use rust_fem_gui::gmsh::GmshConfig;
use rust_fem_gui::jobs::InlineJobRunner;
use rust_fem_gui::ui;
use rust_fem_gui::workflow::WorkflowStep;

const MESH_2D: &str = r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
5
1 1 "left"
1 2 "right"
1 3 "bottom"
1 4 "top"
2 10 "domain"
$EndPhysicalNames
$Nodes
4
1 0.0 0.0 0.0
2 1.0 0.0 0.0
3 1.0 1.0 0.0
4 0.0 1.0 0.0
$EndNodes
$Elements
5
1 1 2 1 1 4 1
2 1 2 2 2 3 2
3 1 2 3 3 4 3
4 1 2 4 4 1 4
5 3 2 10 5 1 2 3 4
$EndElements
"#;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rust-fem-zh-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn inline_state() -> AppState {
    AppState::with_job_runner_and_gmsh(Box::new(InlineJobRunner), GmshConfig::without_gmsh())
}

fn ui_harness(state: AppState) -> Harness<'static, AppState> {
    Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .build_ui_state(|ui, state| ui::show(state, ui), state)
}

fn assert_button(harness: &Harness<'_, AppState>, label: &str) {
    let node = harness.get_by_role_and_label(Role::Button, label);
    assert!(
        !node.accesskit_node().is_disabled(),
        "'{label}' should be an enabled Button with an accessible name"
    );
}

#[test]
fn chinese_first_workflow_start_screen_to_results_probe_has_accessible_names() {
    let dir = temp_dir("primary-path");
    let mesh_path = dir.join("input.msh");
    std::fs::write(&mesh_path, MESH_2D).unwrap();
    let case_path: &Path = &dir.join("project/case.json");

    let mut harness = ui_harness(inline_state());
    harness.run();

    // Start Screen is Chinese-first with accessible action names.
    assert!(harness.query_by_label("Start Screen").is_some());
    for label in [
        "新建 Analysis Case",
        "打开 Analysis Case",
        "打开示例",
        "从 CAD / Mesh 开始…",
        "清除最近案例",
    ] {
        assert!(
            harness.query_all_by_label(label).next().is_some(),
            "Start Screen should show Chinese label '{label}'"
        );
    }
    assert_button(&harness, "新建 Analysis Case");
    assert_button(&harness, "打开 Analysis Case");
    assert_button(&harness, "打开示例");
    assert_button(&harness, "从 CAD / Mesh 开始…");

    // Start from CAD/Mesh guided modal copy and accessible controls.
    harness.get_by_label("从 CAD / Mesh 开始…").click();
    harness.run();
    for label in [
        "新 Analysis Case 路径 (case.json)",
        "输入文件 (.stp/.step/.brep/.geo/.msh)",
        "MeshSizeMax (可选，留空自动)",
        "选择 case.json…",
        "选择输入文件…",
    ] {
        assert!(
            harness.query_by_label(label).is_some(),
            "Start from CAD/Mesh modal should show '{label}'"
        );
    }
    assert_button(&harness, "开始");
    assert_button(&harness, "取消");
    harness
        .state_mut()
        .set_start_cad_mesh_case_path_text(case_path.to_string_lossy());
    harness
        .state_mut()
        .set_start_cad_mesh_input_path_text(mesh_path.to_string_lossy());
    harness.run();
    assert!(
        harness
            .query_by_label("导入 .msh 时跳过 MeshSizeMax")
            .is_some()
    );
    harness.get_by_label("开始").click();
    harness.run();
    harness.run();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Mesh);
    assert_eq!(harness.state().selection(), TreeSelection::Mesh);

    // Mesh workflow: Chinese outline, stage, step action and accessible names.
    assert_button(&harness, "流程步骤 Mesh");
    assert_button(&harness, "生成 Mesh");
    assert_button(&harness, "导入 Mesh");
    assert!(
        harness
            .get_by_role_and_label(Role::Button, "保存")
            .accesskit_node()
            .is_disabled(),
        "Save stays disabled until Material is defined"
    );
    assert!(harness.query_all_by_label("节点: 4").next().is_some());
    assert!(harness.query_all_by_label("域单元: 1").next().is_some());
    assert!(harness.query_by_label("曲线 (dim 1)").is_some());
    assert!(harness.query_by_label("曲面 (dim 2)").is_some());
    assert!(
        harness
            .query_all_by_label("Physical Groups")
            .next()
            .is_some()
    );
    assert!(harness.query_by_label("保存").is_some());
    assert!(harness.query_by_label("主题: 深色").is_some());
    assert_button(&harness, "适配视图");

    // Setup: Material fields, Dirichlet form and Loads form use Chinese copy.
    harness.get_by_label("流程步骤 Setup").click();
    harness.run();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Setup);
    let e_field = harness.get_by_label("杨氏模量 (Pa)");
    e_field.click();
    e_field.set_text_value_accesskit("200000000000");
    harness.run();
    let nu_field = harness.get_by_label("泊松比");
    nu_field.click();
    nu_field.set_text_value_accesskit("0.3");
    harness.run();

    harness.get_by_label("+ Dirichlet").click();
    harness.run();
    assert!(
        harness
            .query_by_label("Boundary Condition (Dirichlet)")
            .is_some()
    );
    assert!(harness.query_by_label("目标 Physical Group").is_some());
    assert!(harness.query_by_label("节点").is_some());
    assert!(harness.query_by_label("分量 分区").is_some());
    assert!(harness.query_by_label("值 (m)").is_some());
    harness.get_by_label("y").click();
    harness.run();

    harness.get_by_label("+ Surface Traction").click();
    harness.run();
    assert!(
        harness
            .query_all_by_label("Surface Traction")
            .next()
            .is_some()
    );
    assert!(harness.query_by_label("Traction Y (N/m²)").is_some());
    harness
        .state_mut()
        .set_surface_traction_group(0, Some("right".into()));
    harness
        .state_mut()
        .set_surface_traction_component_text(0, 1, "-1000");
    harness.run();

    // Solve workflow: Check Model then Solve with Chinese progress/status copy.
    assert_button(&harness, "Check Model");
    harness.get_by_label("Check Model").click();
    harness.run();
    assert!(
        harness
            .query_all_by_label("Check Model 通过")
            .next()
            .is_some()
    );

    harness.get_by_label("流程步骤 Solve").click();
    harness.run();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Solve);
    assert_button(&harness, "Solve");
    harness.get_by_label("Solve").click();
    harness.run();
    harness.run();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Results);
    assert_eq!(harness.state().selection(), TreeSelection::Results);

    // Results workspace: Chinese sections, legend, report rows and probe controls.
    assert!(
        harness
            .query_all_by_label("Analysis Result 已就绪")
            .next()
            .is_some()
    );
    for section in ["显示", "探针", "Analysis Report"] {
        assert!(
            harness.query_by_label(section).is_some(),
            "Results should show Chinese section '{section}'"
        );
    }
    for label in [
        "结果字段",
        "变形",
        "未变形",
        "缩放模式",
        "颜色范围",
        "节点数: 4",
        "域单元数: 1",
        "总 DOFs: 8",
        "自由 DOFs: 4",
    ] {
        assert!(
            harness.query_all_by_label(label).next().is_some(),
            "Results should show Chinese label '{label}'"
        );
    }
    for needle in [
        "图例: 位移幅值 [m]",
        "相对残差:",
        "平衡相对误差:",
        "最大位移范数:",
        "反力和:",
        "有效缩放:",
    ] {
        assert!(
            harness.query_all_by_label_contains(needle).next().is_some(),
            "Results should contain '{needle}'"
        );
    }

    // Probe section: Chinese Max node control + Node Probe key/value rows.
    let max_node = harness
        .query_all_by_label_contains("Max 节点:")
        .next()
        .expect("compact legend should expose a Chinese Max node control")
        .accesskit_node()
        .label()
        .unwrap_or_default();
    harness
        .query_all_by_label_contains("Max 节点:")
        .next()
        .unwrap()
        .click();
    harness.run();
    assert!(harness.query_all_by_label("Node Probe").next().is_some());
    assert!(
        harness
            .query_all_by_label_contains("当前字段 (位移幅值):")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("位移幅值:")
            .next()
            .is_some()
    );
    assert!(max_node.starts_with("Max 节点:"));

    // Viewport Chinese controls and accessible names.
    assert_button(&harness, "适配视图");
    assert_button(&harness, "XY");
    assert_button(&harness, "X 轴视图");
    assert_button(&harness, "Y 轴视图");
    assert!(harness.query_by_label("比例尺").is_some());
    assert!(
        harness
            .query_by_role_and_label(Role::Canvas, "3D 视口画布")
            .is_some()
    );

    // Menus and app bar remain Chinese-first.
    for label in ["文件", "分析", "帮助"] {
        assert!(harness.query_all_by_label(label).next().is_some());
    }
    assert_button(&harness, "保存");
    assert_button(&harness, "主题: 深色");
    assert_button(&harness, "Diagnostics Drawer");
    let _ = std::fs::remove_dir_all(&dir);
}
