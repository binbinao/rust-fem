use approx::assert_relative_eq;
use rust_fem::io::{CaseConfig, DirichletSpec, MaterialSpec, NodalForceSpec, SurfaceTractionSpec};
use rust_fem::material::ElasticityKind;
use rust_fem::mesh::{Cell, CellType, Mesh, PhysicalGroup, structured_hex, structured_quad};
use rust_fem::validation::{
    ValidationCode, ValidationDetail, ValidationSeverity, ValidationTarget, validate,
};

fn case_2d(youngs_modulus: f64, poisson_ratio: f64, kind: ElasticityKind) -> CaseConfig {
    CaseConfig {
        mesh_path: "unused.msh".into(),
        material: MaterialSpec {
            model: rust_fem::material::MaterialModel::LinearElastic,
            youngs_modulus,
            poisson_ratio,
            kind,
            yield_stress: None,
            hardening_modulus: None,
        },
        dirichlet: Vec::new(),
        surface_tractions: Vec::new(),
        nodal_forces: Vec::new(),
        body_force: [0.0; 3],
        output_vtu: None,
        output_json: None,
        nonlinear: None,
    }
}

fn valid_2d_case() -> CaseConfig {
    let mut cfg = case_2d(200e9, 0.3, ElasticityKind::PlaneStress);
    cfg.dirichlet.push(DirichletSpec {
        group: Some("left".into()),
        node: None,
        components: vec![0, 1],
        value: Some(0.0),
    });
    cfg.surface_tractions.push(SurfaceTractionSpec {
        group: "right".into(),
        traction: [1.0e6, 0.0, 0.0],
    });
    cfg
}

fn valid_3d_case() -> CaseConfig {
    let mut cfg = case_2d(210e9, 0.25, ElasticityKind::ThreeDimensional);
    cfg.dirichlet.push(DirichletSpec {
        group: Some("left".into()),
        node: None,
        components: vec![0, 1, 2],
        value: None,
    });
    cfg.surface_tractions.push(SurfaceTractionSpec {
        group: "right".into(),
        traction: [0.0, 0.0, 1.0e5],
    });
    cfg
}

fn has_code(issues: &[rust_fem::validation::ValidationIssue], code: ValidationCode) -> bool {
    issues.iter().any(|issue| issue.code == code)
}

#[test]
fn valid_2d_and_3d_cases_have_no_issues() {
    let mesh_2d: Mesh = structured_quad(2, 2, 1.0, 1.0, false);
    assert_eq!(validate(&mesh_2d, &valid_2d_case()), Vec::new());

    let mesh_3d = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, true);
    assert_eq!(validate(&mesh_3d, &valid_3d_case()), Vec::new());
}

#[test]
fn collects_all_structural_issues_without_fail_fast() {
    let mesh = structured_quad(1, 1, 1.0, 1.0, false);
    let mut cfg = case_2d(0.0, 1.5, ElasticityKind::ThreeDimensional);
    cfg.dirichlet = vec![
        DirichletSpec {
            group: Some("domain".into()),
            node: None,
            components: vec![0],
            value: None,
        },
        DirichletSpec {
            group: None,
            node: Some(99),
            components: vec![0],
            value: None,
        },
        DirichletSpec {
            group: Some("nope".into()),
            node: None,
            components: vec![0, 2],
            value: Some(f64::NAN),
        },
        DirichletSpec {
            group: None,
            node: None,
            components: Vec::new(),
            value: None,
        },
    ];
    cfg.surface_tractions = vec![
        SurfaceTractionSpec {
            group: "domain".into(),
            traction: [0.0, 0.0, 0.0],
        },
        SurfaceTractionSpec {
            group: "nope".into(),
            traction: [f64::NAN, 0.0, 0.0],
        },
        SurfaceTractionSpec {
            group: "right".into(),
            traction: [0.0, 0.0, 1.0],
        },
    ];
    cfg.nodal_forces = vec![
        NodalForceSpec {
            node: 99,
            force: [f64::INFINITY, 0.0, 0.0],
        },
        NodalForceSpec {
            node: 0,
            force: [0.0, 0.0, 1.0],
        },
    ];
    cfg.body_force = [0.0, f64::NAN, 1.0];

    let issues = validate(&mesh, &cfg);
    let expected_codes = [
        ValidationCode::MaterialYoungsModulusInvalid,
        ValidationCode::MaterialPoissonRatioInvalid,
        ValidationCode::MaterialKindIncompatible,
        ValidationCode::DirichletGroupInvalidDimension,
        ValidationCode::DirichletNodeOutOfBounds,
        ValidationCode::DirichletGroupNotFound,
        ValidationCode::DirichletComponentOutOfBounds,
        ValidationCode::DirichletValueNotFinite,
        ValidationCode::DirichletInvalidReference,
        ValidationCode::DirichletComponentsEmpty,
        ValidationCode::SurfaceTractionGroupInvalidDimension,
        ValidationCode::SurfaceTractionGroupNotFound,
        ValidationCode::SurfaceTractionNotFinite,
        ValidationCode::SurfaceTractionOutOfPlane,
        ValidationCode::NodalForceNodeOutOfBounds,
        ValidationCode::NodalForceNotFinite,
        ValidationCode::NodalForceOutOfPlane,
        ValidationCode::BodyForceNotFinite,
        ValidationCode::BodyForceOutOfPlane,
    ];
    for code in expected_codes {
        assert!(
            has_code(&issues, code),
            "missing issue code {code}: {issues:#?}"
        );
    }
    assert!(
        issues.len() >= expected_codes.len(),
        "expected collected issues, got {}",
        issues.len()
    );
    assert!(
        issues
            .iter()
            .all(|issue| issue.severity == ValidationSeverity::Error)
    );
    assert!(issues.iter().any(|issue| matches!(
        &issue.target,
        ValidationTarget::ConfigField(field) if field == "material.youngs_modulus"
    )));
    assert!(issues.iter().any(|issue| matches!(
        &issue.target,
        ValidationTarget::PhysicalGroup { dimension: 2, tag: 10, name: Some(name) } if name == "domain"
    )));
    assert!(issues.iter().any(|issue| matches!(
        &issue.target,
        ValidationTarget::Dirichlet { index: 2, group: Some(group), node: None } if group == "nope"
    )));
    assert!(issues.iter().any(|issue| matches!(
        &issue.target,
        ValidationTarget::SurfaceTraction { index: 1, group } if group == "nope"
    )));
    assert!(issues.iter().any(|issue| issue.code == ValidationCode::SurfaceTractionGroupInvalidDimension
        && matches!(&issue.target, ValidationTarget::PhysicalGroup { dimension: 2, tag: 10, name: Some(name) } if name == "domain")));
}

#[test]
fn dirichlet_conflicts_are_reported_and_equivalent_values_are_allowed() {
    let mesh = structured_quad(2, 2, 1.0, 1.0, false);
    let mut cfg = valid_2d_case();
    cfg.dirichlet = vec![
        DirichletSpec {
            group: None,
            node: Some(0),
            components: vec![0],
            value: Some(0.0),
        },
        DirichletSpec {
            group: None,
            node: Some(0),
            components: vec![0],
            value: Some(1.0),
        },
        DirichletSpec {
            group: None,
            node: Some(2),
            components: vec![0],
            value: Some(0.25),
        },
        DirichletSpec {
            group: Some("right".into()),
            node: None,
            components: vec![0],
            value: Some(0.25 + 1.0e-13),
        },
    ];

    let issues = validate(&mesh, &cfg);
    let conflicts: Vec<_> = issues
        .iter()
        .filter(|issue| issue.code == ValidationCode::DirichletConstraintConflict)
        .collect();
    assert_eq!(conflicts.len(), 1, "unexpected issues: {issues:#?}");
    let conflict = conflicts[0];
    assert!(matches!(
        &conflict.target,
        ValidationTarget::Node {
            index: 0,
            component: Some(0)
        }
    ));
    assert!(matches!(
        conflict.detail,
        Some(ValidationDetail::ConstraintConflict {
            existing_value: 0.0,
            new_value: 1.0,
        })
    ));
}

#[test]
fn jacobian_issues_include_cell_metadata_and_keep_signed_det_j() {
    let mesh = Mesh {
        dim: 2,
        nodes: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [3.0, 0.0, 0.0],
        ],
        cells: vec![
            Cell {
                id: 7,
                cell_type: CellType::Tri3,
                nodes: vec![0, 1, 2],
                physical_tag: Some(1),
            },
            Cell {
                id: 42,
                cell_type: CellType::Tri3,
                nodes: vec![1, 3, 4],
                physical_tag: Some(1),
            },
        ],
        physical_groups: Vec::new(),
    };

    let issues = validate(&mesh, &case_2d(200e9, 0.3, ElasticityKind::PlaneStress));
    assert_eq!(issues.len(), 1, "unexpected issues: {issues:#?}");
    let issue = &issues[0];
    assert_eq!(issue.code, ValidationCode::MeshNegativeJacobian);
    assert!(matches!(
        &issue.target,
        ValidationTarget::Cell {
            cell_type: CellType::Tri3,
            domain_index: Some(1),
            cell_id: 42,
            nodes,
        } if nodes == &vec![1, 3, 4]
    ));
    match issue.detail {
        Some(ValidationDetail::Jacobian { det_j, threshold }) => {
            assert!(det_j.is_finite());
            assert!(
                det_j < -threshold,
                "signed negative det_j expected (no abs), got {det_j}"
            );
            assert_relative_eq!(threshold, 1e-14, max_relative = 0.0);
        }
        ref other => panic!("unexpected detail: {other:?}"),
    }
}

#[test]
fn non_finite_and_tiny_jacobians_are_collected_and_3d_is_covered() {
    let mesh_2d = Mesh {
        dim: 2,
        nodes: vec![
            [0.0, 0.0, 0.0],
            [1.0e-8, 0.0, 0.0],
            [0.0, 1.0e-8, 0.0],
            [f64::NAN, 0.0, 0.0],
        ],
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Tri3,
                nodes: vec![0, 1, 2],
                physical_tag: Some(1),
            },
            Cell {
                id: 2,
                cell_type: CellType::Tri3,
                nodes: vec![0, 3, 2],
                physical_tag: Some(1),
            },
        ],
        physical_groups: Vec::new(),
    };
    let issues = validate(&mesh_2d, &case_2d(200e9, 0.3, ElasticityKind::PlaneStress));
    let jacobian: Vec<_> = issues
        .iter()
        .filter(|issue| issue.code == ValidationCode::MeshNegativeJacobian)
        .collect();
    assert_eq!(jacobian.len(), 2, "unexpected issues: {issues:#?}");
    assert!(matches!(
        jacobian[0].target,
        ValidationTarget::Cell {
            domain_index: Some(0),
            cell_id: 1,
            ..
        }
    ));
    match jacobian[0].detail {
        Some(ValidationDetail::Jacobian { det_j, threshold }) => {
            assert!(det_j.is_finite());
            assert!(det_j <= threshold);
            assert!(det_j > 0.0, "tiny positive det_j must not be abs-masked");
        }
        ref other => panic!("unexpected detail: {other:?}"),
    }
    assert!(matches!(
        jacobian[1].target,
        ValidationTarget::Cell {
            domain_index: Some(1),
            cell_id: 2,
            ..
        }
    ));
    match jacobian[1].detail {
        Some(ValidationDetail::Jacobian { det_j, .. }) => assert!(det_j.is_nan()),
        ref other => panic!("unexpected detail: {other:?}"),
    }

    let mesh_3d = Mesh {
        dim: 3,
        nodes: vec![
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ],
        cells: vec![Cell {
            id: 77,
            cell_type: CellType::Tet4,
            nodes: vec![0, 1, 2, 3],
            physical_tag: Some(1),
        }],
        physical_groups: Vec::new(),
    };
    let issues_3d = validate(
        &mesh_3d,
        &case_2d(200e9, 0.3, ElasticityKind::ThreeDimensional),
    );
    assert_eq!(issues_3d.len(), 1, "unexpected issues: {issues_3d:#?}");
    assert_eq!(issues_3d[0].code, ValidationCode::MeshNegativeJacobian);
    assert!(matches!(
        issues_3d[0].target,
        ValidationTarget::Cell {
            cell_type: CellType::Tet4,
            domain_index: Some(0),
            cell_id: 77,
            ..
        }
    ));
}

#[test]
fn duplicate_domain_cells_are_reported_but_shared_boundary_cells_are_allowed() {
    let mesh = Mesh {
        dim: 2,
        nodes: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ],
        cells: vec![
            Cell {
                id: 10,
                cell_type: CellType::Tri3,
                nodes: vec![0, 1, 2],
                physical_tag: Some(1),
            },
            Cell {
                id: 20,
                cell_type: CellType::Tri3,
                nodes: vec![1, 2, 0],
                physical_tag: Some(1),
            },
            Cell {
                id: 30,
                cell_type: CellType::Line2,
                nodes: vec![0, 1],
                physical_tag: Some(2),
            },
            Cell {
                id: 31,
                cell_type: CellType::Line2,
                nodes: vec![0, 1],
                physical_tag: Some(3),
            },
        ],
        physical_groups: vec![
            PhysicalGroup {
                dimension: 1,
                tag: 2,
                name: Some("edge_a".into()),
            },
            PhysicalGroup {
                dimension: 1,
                tag: 3,
                name: Some("edge_b".into()),
            },
        ],
    };

    let issues = validate(&mesh, &case_2d(200e9, 0.3, ElasticityKind::PlaneStress));
    assert_eq!(issues.len(), 1, "unexpected issues: {issues:#?}");
    let issue = &issues[0];
    assert_eq!(issue.code, ValidationCode::MeshDuplicateDomain);
    assert!(matches!(
        &issue.target,
        ValidationTarget::Cell {
            cell_type: CellType::Tri3,
            domain_index: Some(1),
            cell_id: 20,
            nodes,
        } if nodes == &vec![1, 2, 0]
    ));
    assert_eq!(
        issue.detail,
        Some(ValidationDetail::DuplicateDomain {
            original_domain_index: 0,
            original_cell_id: 10,
        })
    );
}

#[test]
fn degenerate_traction_boundary_cells_are_reported_only_when_referenced() {
    // 2D: zero-length Line2 boundary edge referenced by a surface traction.
    let mesh_2d = Mesh {
        dim: 2,
        nodes: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
        ],
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Tri3,
                nodes: vec![0, 1, 2],
                physical_tag: Some(1),
            },
            Cell {
                id: 2,
                cell_type: CellType::Line2,
                nodes: vec![0, 3],
                physical_tag: Some(20),
            },
        ],
        physical_groups: vec![PhysicalGroup {
            dimension: 1,
            tag: 20,
            name: Some("load_edge".into()),
        }],
    };
    let mut cfg_2d = case_2d(200e9, 0.3, ElasticityKind::PlaneStress);
    assert_eq!(validate(&mesh_2d, &cfg_2d), Vec::new());
    cfg_2d.surface_tractions.push(SurfaceTractionSpec {
        group: "load_edge".into(),
        traction: [0.0, 0.0, 0.0],
    });
    let issues_2d = validate(&mesh_2d, &cfg_2d);
    assert_eq!(issues_2d.len(), 1, "unexpected issues: {issues_2d:#?}");
    let issue_2d = &issues_2d[0];
    assert_eq!(issue_2d.code, ValidationCode::MeshDegenerateBoundary);
    assert!(matches!(
        &issue_2d.target,
        ValidationTarget::Cell {
            cell_type: CellType::Line2,
            domain_index: None,
            cell_id: 2,
            nodes,
        } if nodes == &vec![0, 3]
    ));
    match issue_2d.detail {
        Some(ValidationDetail::BoundaryLength { length, threshold }) => {
            assert_relative_eq!(length, 0.0, epsilon = 1e-20);
            assert_relative_eq!(threshold, 1e-14, max_relative = 0.0);
        }
        ref other => panic!("unexpected detail: {other:?}"),
    }

    // 3D: zero-area Tri3 boundary face on a valid Tet4 domain.
    let mesh_3d = Mesh {
        dim: 3,
        nodes: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [2.0, 0.0, 0.0],
        ],
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Tet4,
                nodes: vec![0, 1, 2, 3],
                physical_tag: Some(1),
            },
            Cell {
                id: 9,
                cell_type: CellType::Tri3,
                nodes: vec![0, 1, 4],
                physical_tag: Some(31),
            },
        ],
        physical_groups: vec![PhysicalGroup {
            dimension: 2,
            tag: 31,
            name: Some("load_face".into()),
        }],
    };
    let mut cfg_3d = case_2d(200e9, 0.3, ElasticityKind::ThreeDimensional);
    cfg_3d.surface_tractions.push(SurfaceTractionSpec {
        group: "load_face".into(),
        traction: [0.0, 0.0, 1.0],
    });
    let issues_3d = validate(&mesh_3d, &cfg_3d);
    assert_eq!(issues_3d.len(), 1, "unexpected issues: {issues_3d:#?}");
    let issue_3d = &issues_3d[0];
    assert_eq!(issue_3d.code, ValidationCode::MeshDegenerateBoundary);
    assert!(matches!(
        &issue_3d.target,
        ValidationTarget::Cell {
            cell_type: CellType::Tri3,
            domain_index: None,
            cell_id: 9,
            nodes,
        } if nodes == &vec![0, 1, 4]
    ));
    match issue_3d.detail {
        Some(ValidationDetail::BoundaryArea { area, threshold }) => {
            assert_relative_eq!(area, 0.0, epsilon = 1e-20);
            assert_relative_eq!(threshold, 1e-14, max_relative = 0.0);
        }
        ref other => panic!("unexpected detail: {other:?}"),
    }
}

#[test]
fn mesh_dimension_and_domain_cell_presence_are_validated() {
    let mesh_1d = Mesh {
        dim: 1,
        nodes: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        cells: vec![Cell {
            id: 1,
            cell_type: CellType::Line2,
            nodes: vec![0, 1],
            physical_tag: None,
        }],
        physical_groups: Vec::new(),
    };
    let issues = validate(&mesh_1d, &case_2d(200e9, 0.3, ElasticityKind::PlaneStress));
    assert!(has_code(&issues, ValidationCode::MeshInvalidDimension));

    let mesh_without_domain = Mesh {
        dim: 2,
        nodes: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        cells: vec![Cell {
            id: 1,
            cell_type: CellType::Line2,
            nodes: vec![0, 1],
            physical_tag: Some(1),
        }],
        physical_groups: Vec::new(),
    };
    let issues = validate(
        &mesh_without_domain,
        &case_2d(200e9, 0.3, ElasticityKind::PlaneStress),
    );
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].code, ValidationCode::MeshNoDomainCells);
    assert_eq!(issues[0].target, ValidationTarget::Mesh);

    let invalid_connectivity = Mesh {
        dim: 2,
        nodes: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        cells: vec![Cell {
            id: 5,
            cell_type: CellType::Tri3,
            nodes: vec![0, 1, 99],
            physical_tag: Some(1),
        }],
        physical_groups: Vec::new(),
    };
    let issues = validate(
        &invalid_connectivity,
        &case_2d(200e9, 0.3, ElasticityKind::PlaneStress),
    );
    assert_eq!(issues.len(), 1, "unexpected issues: {issues:#?}");
    assert_eq!(issues[0].code, ValidationCode::MeshInvalidConnectivity);
    assert!(matches!(
        issues[0].target,
        ValidationTarget::Cell {
            domain_index: Some(0),
            cell_id: 5,
            ..
        }
    ));
}

#[test]
fn dirichlet_group_referencing_out_of_bounds_node_is_reported() {
    let mesh = Mesh {
        dim: 2,
        nodes: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Tri3,
                nodes: vec![0, 1, 2],
                physical_tag: Some(1),
            },
            Cell {
                id: 2,
                cell_type: CellType::Line2,
                nodes: vec![0, 99],
                physical_tag: Some(7),
            },
        ],
        physical_groups: vec![PhysicalGroup {
            dimension: 1,
            tag: 7,
            name: Some("bad_group".into()),
        }],
    };
    let mut cfg = case_2d(200e9, 0.3, ElasticityKind::PlaneStress);
    cfg.dirichlet.push(DirichletSpec {
        group: Some("bad_group".into()),
        node: None,
        components: vec![0],
        value: None,
    });

    let issues = validate(&mesh, &cfg);
    assert_eq!(issues.len(), 1, "unexpected issues: {issues:#?}");
    assert_eq!(issues[0].code, ValidationCode::DirichletNodeOutOfBounds);
    assert!(matches!(
        &issues[0].target,
        ValidationTarget::Dirichlet {
            index: 0,
            group: Some(group),
            node: None,
        } if group == "bad_group"
    ));
}

#[test]
fn degenerate_quad4_boundary_face_is_reported_in_3d() {
    let mesh = Mesh {
        dim: 3,
        nodes: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [2.0, 0.0, 0.0],
            [3.0, 0.0, 0.0],
        ],
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Tet4,
                nodes: vec![0, 1, 2, 3],
                physical_tag: Some(1),
            },
            Cell {
                id: 2,
                cell_type: CellType::Quad4,
                nodes: vec![0, 1, 5, 4],
                physical_tag: Some(32),
            },
        ],
        physical_groups: vec![PhysicalGroup {
            dimension: 2,
            tag: 32,
            name: Some("load_quad".into()),
        }],
    };
    let mut cfg = case_2d(200e9, 0.3, ElasticityKind::ThreeDimensional);
    cfg.surface_tractions.push(SurfaceTractionSpec {
        group: "load_quad".into(),
        traction: [0.0, 0.0, 1.0],
    });

    let issues = validate(&mesh, &cfg);
    assert_eq!(issues.len(), 1, "unexpected issues: {issues:#?}");
    assert_eq!(issues[0].code, ValidationCode::MeshDegenerateBoundary);
    assert!(matches!(
        &issues[0].target,
        ValidationTarget::Cell {
            cell_type: CellType::Quad4,
            domain_index: None,
            cell_id: 2,
            nodes,
        } if nodes == &vec![0, 1, 5, 4]
    ));
    match issues[0].detail {
        Some(ValidationDetail::BoundaryArea { area, threshold }) => {
            assert_relative_eq!(area, 0.0, epsilon = 1e-20);
            assert_relative_eq!(threshold, 1e-14, max_relative = 0.0);
        }
        ref other => panic!("unexpected detail: {other:?}"),
    }
}

#[test]
fn hex8_jacobian_path_is_validated() {
    let mut mesh = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false);
    let cfg = case_2d(200e9, 0.3, ElasticityKind::ThreeDimensional);
    assert_eq!(validate(&mesh, &cfg), Vec::new());

    for (top, bottom) in [(4, 0), (5, 1), (6, 2), (7, 3)] {
        mesh.nodes[top] = mesh.nodes[bottom];
    }
    let issues = validate(&mesh, &cfg);
    let jacobian: Vec<_> = issues
        .iter()
        .filter(|issue| issue.code == ValidationCode::MeshNegativeJacobian)
        .collect();
    assert_eq!(jacobian.len(), 1, "unexpected issues: {issues:#?}");
    assert!(matches!(
        jacobian[0].target,
        ValidationTarget::Cell {
            cell_type: CellType::Hex8,
            domain_index: Some(0),
            ..
        }
    ));
}

#[test]
fn nonlinear_materials_and_nonlinear_block_validate_cleanly() {
    use rust_fem::io::NonlinearConfig;
    use rust_fem::material::MaterialModel;

    let mesh_2d = structured_quad(2, 2, 1.0, 1.0, false);
    for model in [MaterialModel::J2Plasticity, MaterialModel::NeoHookean] {
        let mut cfg = valid_2d_case();
        cfg.material.model = model;
        cfg.material.kind = ElasticityKind::PlaneStrain;
        cfg.material.yield_stress = Some(250.0e6);
        cfg.material.hardening_modulus = Some(1.0e9);
        cfg.nonlinear = Some(NonlinearConfig::default());
        assert_eq!(validate(&mesh_2d, &cfg), Vec::new(), "model {model:?}");
    }

    let mesh_3d = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, true);
    for model in [MaterialModel::J2Plasticity, MaterialModel::NeoHookean] {
        let mut cfg = valid_3d_case();
        cfg.material.model = model;
        cfg.material.yield_stress = Some(250.0e6);
        cfg.material.hardening_modulus = Some(0.0);
        assert_eq!(validate(&mesh_3d, &cfg), Vec::new(), "model {model:?}");
    }
}

#[test]
fn j2_parameters_missing_or_invalid_report_stable_codes() {
    use rust_fem::material::MaterialModel;

    let mesh = structured_quad(1, 1, 1.0, 1.0, false);
    let mut cfg = valid_2d_case();
    cfg.material.model = MaterialModel::J2Plasticity;
    cfg.material.kind = ElasticityKind::PlaneStrain;
    cfg.material.yield_stress = None;
    cfg.material.hardening_modulus = None;
    let issues = validate(&mesh, &cfg);
    assert!(
        has_code(&issues, ValidationCode::MaterialYieldStressInvalid),
        "{issues:#?}"
    );
    assert!(
        has_code(&issues, ValidationCode::MaterialHardeningModulusInvalid),
        "{issues:#?}"
    );
    assert!(
        issues
            .iter()
            .all(|issue| issue.severity == ValidationSeverity::Error)
    );
    assert!(issues.iter().any(|issue| matches!(
        &issue.target,
        ValidationTarget::ConfigField(field) if field == "material.yield_stress"
    )));
    assert!(issues.iter().any(|issue| matches!(
        &issue.target,
        ValidationTarget::ConfigField(field) if field == "material.hardening_modulus"
    )));

    for (yield_stress, hardening_modulus) in [
        (Some(0.0), Some(-1.0)),
        (Some(-1.0), Some(-0.5)),
        (Some(f64::NAN), Some(f64::NAN)),
        (Some(f64::INFINITY), Some(f64::INFINITY)),
    ] {
        cfg.material.yield_stress = yield_stress;
        cfg.material.hardening_modulus = hardening_modulus;
        let issues = validate(&mesh, &cfg);
        assert!(
            has_code(&issues, ValidationCode::MaterialYieldStressInvalid),
            "yield {yield_stress:?}: {issues:#?}"
        );
        assert!(
            has_code(&issues, ValidationCode::MaterialHardeningModulusInvalid),
            "hardening {hardening_modulus:?}: {issues:#?}"
        );
    }

    // hardening_modulus = 0 is valid ideal plasticity.
    cfg.material.yield_stress = Some(250.0e6);
    cfg.material.hardening_modulus = Some(0.0);
    assert_eq!(validate(&mesh, &cfg), Vec::new());
}

#[test]
fn nonlinear_plane_stress_and_unsupported_model_are_rejected() {
    use rust_fem::material::MaterialModel;

    let mesh = structured_quad(1, 1, 1.0, 1.0, false);
    for model in [MaterialModel::J2Plasticity, MaterialModel::NeoHookean] {
        let mut cfg = valid_2d_case();
        cfg.material.model = model;
        cfg.material.kind = ElasticityKind::PlaneStress;
        cfg.material.yield_stress = Some(250.0e6);
        cfg.material.hardening_modulus = Some(1.0e9);
        let issues = validate(&mesh, &cfg);
        assert!(
            has_code(&issues, ValidationCode::MaterialModelKindUnsupported),
            "model {model:?}: {issues:#?}"
        );
        assert!(issues.iter().any(|issue| matches!(
            &issue.target,
            ValidationTarget::ConfigField(field) if field == "material.kind"
        )));
    }

    let mut cfg = valid_2d_case();
    cfg.material.model = MaterialModel::Unsupported;
    let issues = validate(&mesh, &cfg);
    assert!(
        has_code(&issues, ValidationCode::MaterialModelKindUnsupported),
        "{issues:#?}"
    );
    assert!(issues.iter().any(|issue| matches!(
        &issue.target,
        ValidationTarget::ConfigField(field) if field == "material.model"
    )));
}

#[test]
fn nonlinear_config_invalid_values_are_all_collected() {
    use rust_fem::io::NonlinearConfig;
    use rust_fem::material::MaterialModel;

    let mesh = structured_quad(1, 1, 1.0, 1.0, false);
    let mut cfg = valid_2d_case();
    cfg.material.model = MaterialModel::J2Plasticity;
    cfg.material.kind = ElasticityKind::PlaneStrain;
    cfg.material.yield_stress = Some(250.0e6);
    cfg.material.hardening_modulus = Some(1.0e9);
    let nonlinear = NonlinearConfig {
        initial_increment: 2.0,
        min_increment: 0.0,
        max_increment: 1.5,
        max_iterations: 0,
        residual_tolerance: 0.0,
        displacement_tolerance: f64::NAN,
        max_steps: 0,
    };
    cfg.nonlinear = Some(nonlinear);
    let issues = validate(&mesh, &cfg);
    let invalid: Vec<_> = issues
        .iter()
        .filter(|issue| issue.code == ValidationCode::NonlinearConfigInvalid)
        .collect();
    assert!(
        invalid.len() >= 7,
        "expected one issue per invalid field: {issues:#?}"
    );
    for field in [
        "nonlinear.initial_increment",
        "nonlinear.min_increment",
        "nonlinear.max_increment",
        "nonlinear.max_iterations",
        "nonlinear.residual_tolerance",
        "nonlinear.displacement_tolerance",
        "nonlinear.max_steps",
    ] {
        assert!(
            invalid.iter().any(|issue| matches!(
                &issue.target,
                ValidationTarget::ConfigField(path) if path == field
            )),
            "missing issue for {field}: {issues:#?}"
        );
    }

    // Ordering violation and negative limits.
    let mut cfg = valid_2d_case();
    cfg.material.model = MaterialModel::J2Plasticity;
    cfg.material.kind = ElasticityKind::PlaneStrain;
    cfg.material.yield_stress = Some(250.0e6);
    cfg.material.hardening_modulus = Some(1.0e9);
    cfg.nonlinear = Some(NonlinearConfig {
        initial_increment: 0.1,
        min_increment: 0.2,
        max_increment: 0.5,
        max_iterations: -1,
        residual_tolerance: 1e-8,
        displacement_tolerance: 1e-8,
        max_steps: -3,
    });
    let issues = validate(&mesh, &cfg);
    let invalid: Vec<_> = issues
        .iter()
        .filter(|issue| issue.code == ValidationCode::NonlinearConfigInvalid)
        .collect();
    assert!(
        invalid.iter().any(|issue| matches!(
            &issue.target,
            ValidationTarget::ConfigField(path) if path == "nonlinear.initial_increment"
        )),
        "{issues:#?}"
    );
    assert!(
        invalid.iter().any(|issue| matches!(
            &issue.target,
            ValidationTarget::ConfigField(path) if path == "nonlinear.max_iterations"
        )),
        "{issues:#?}"
    );
    assert!(
        invalid.iter().any(|issue| matches!(
            &issue.target,
            ValidationTarget::ConfigField(path) if path == "nonlinear.max_steps"
        )),
        "{issues:#?}"
    );
}

#[test]
fn linear_material_with_nonlinear_block_is_not_applicable() {
    use rust_fem::io::NonlinearConfig;

    let mesh = structured_quad(1, 1, 1.0, 1.0, false);
    let mut cfg = valid_2d_case();
    cfg.nonlinear = Some(NonlinearConfig::default());
    let issues = validate(&mesh, &cfg);
    assert_eq!(issues.len(), 1, "unexpected issues: {issues:#?}");
    assert_eq!(issues[0].code, ValidationCode::NonlinearConfigNotApplicable);
    assert_eq!(issues[0].severity, ValidationSeverity::Error);
    assert!(matches!(
        &issues[0].target,
        ValidationTarget::ConfigField(field) if field == "nonlinear"
    ));

    // Invalid nonlinear values on a linear material report both problems.
    cfg.nonlinear = Some(NonlinearConfig {
        max_iterations: 0,
        ..NonlinearConfig::default()
    });
    let issues = validate(&mesh, &cfg);
    assert!(
        has_code(&issues, ValidationCode::NonlinearConfigNotApplicable),
        "{issues:#?}"
    );
    assert!(
        has_code(&issues, ValidationCode::NonlinearConfigInvalid),
        "{issues:#?}"
    );
}

#[test]
fn material_and_nonlinear_issues_are_collected_without_fail_fast() {
    use rust_fem::io::NonlinearConfig;
    use rust_fem::material::MaterialModel;

    let mesh = structured_quad(1, 1, 1.0, 1.0, false);
    let mut cfg = valid_2d_case();
    cfg.material.model = MaterialModel::J2Plasticity;
    cfg.material.kind = ElasticityKind::PlaneStress;
    cfg.material.youngs_modulus = 0.0;
    cfg.material.poisson_ratio = 2.0;
    cfg.material.yield_stress = Some(-10.0);
    cfg.material.hardening_modulus = Some(-5.0);
    cfg.nonlinear = Some(NonlinearConfig {
        min_increment: 0.0,
        max_iterations: 0,
        ..NonlinearConfig::default()
    });
    let issues = validate(&mesh, &cfg);
    for code in [
        ValidationCode::MaterialYoungsModulusInvalid,
        ValidationCode::MaterialPoissonRatioInvalid,
        ValidationCode::MaterialModelKindUnsupported,
        ValidationCode::MaterialYieldStressInvalid,
        ValidationCode::MaterialHardeningModulusInvalid,
        ValidationCode::NonlinearConfigInvalid,
    ] {
        assert!(has_code(&issues, code), "missing {code}: {issues:#?}");
    }
    assert!(issues.len() >= 6, "expected collected issues: {issues:#?}");
}
