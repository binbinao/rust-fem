//! Boundary Condition / Load editor state, summaries, and inline validation.
//!
//! `CaseConfig` remains the single source of truth. The draft stored in
//! `AppState::bc_draft` only holds in-progress text buffers for the currently
//! selected list item; semantic edits are synced immediately into `CaseConfig`
//! through `AppState` commands.

use rust_fem::io::{DirichletSpec, NodalForceSpec, SurfaceTractionSpec};
use rust_fem::mesh::PhysicalGroup;
use rust_fem::validation::{ValidationCode, ValidationIssue, ValidationTarget, validate_bc_loads};

use crate::app::{AppState, TreeSelection};
use crate::geometry_descriptor;
use crate::ui::strings;
use crate::viewport::Highlight;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhysicalGroupChoice {
    pub index: usize,
    pub dimension: usize,
    pub tag: i32,
    pub name: Option<String>,
    pub descriptor: String,
    pub key: String,
    pub label: String,
}

pub fn physical_group_key(group: &PhysicalGroup, all_groups: &[PhysicalGroup]) -> String {
    if let Some(name) = &group.name {
        let same_name = all_groups
            .iter()
            .filter(|other| other.name.as_deref() == Some(name.as_str()))
            .count();
        if same_name == 1 {
            return name.clone();
        }
    }
    let same_tag = all_groups
        .iter()
        .filter(|other| other.tag == group.tag)
        .count();
    if same_tag == 1 {
        return group.tag.to_string();
    }
    format!("dim {}:tag {}", group.dimension, group.tag)
}

pub fn physical_group_label(group: &PhysicalGroup, descriptor: &str) -> String {
    let name = group.name.as_deref().unwrap_or(strings::GROUP_UNNAMED);
    format!(
        "{name} · {descriptor} (dim {}, tag {})",
        group.dimension, group.tag
    )
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DirichletErrors {
    pub reference: Option<String>,
    pub node: Option<String>,
    pub components: Option<String>,
    pub value: Option<String>,
    pub other: Vec<String>,
}

impl DirichletErrors {
    pub fn is_empty(&self) -> bool {
        self.reference.is_none()
            && self.node.is_none()
            && self.components.is_none()
            && self.value.is_none()
            && self.other.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SurfaceTractionErrors {
    pub group: Option<String>,
    pub components: [Option<String>; 3],
    pub vector: Option<String>,
    pub other: Vec<String>,
}

impl SurfaceTractionErrors {
    pub fn is_empty(&self) -> bool {
        self.group.is_none()
            && self.components.iter().all(Option::is_none)
            && self.vector.is_none()
            && self.other.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodalForceErrors {
    pub node: Option<String>,
    pub components: [Option<String>; 3],
    pub vector: Option<String>,
    pub other: Vec<String>,
}

impl NodalForceErrors {
    pub fn is_empty(&self) -> bool {
        self.node.is_none()
            && self.components.iter().all(Option::is_none)
            && self.vector.is_none()
            && self.other.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum BcFormDraft {
    Dirichlet(DirichletDraft),
    SurfaceTraction(SurfaceTractionDraft),
    NodalForce(NodalForceDraft),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DirichletDraft {
    pub index: usize,
    pub use_node: bool,
    pub node_text: String,
    pub value_text: String,
    pub node_parse_error: Option<String>,
    pub value_parse_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SurfaceTractionDraft {
    pub index: usize,
    pub component_texts: [String; 3],
    pub parse_errors: [Option<String>; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NodalForceDraft {
    pub index: usize,
    pub node_text: String,
    pub node_parse_error: Option<String>,
    pub component_texts: [String; 3],
    pub parse_errors: [Option<String>; 3],
}

fn push_error(slot: &mut Option<String>, message: impl Into<String>) {
    let message = message.into();
    match slot {
        Some(existing) => {
            if !existing.contains(&message) {
                existing.push_str("; ");
                existing.push_str(&message);
            }
        }
        None => *slot = Some(message),
    }
}

fn parse_optional_f64(text: &str) -> Result<Option<f64>, &'static str> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value = trimmed
        .parse::<f64>()
        .map_err(|_| strings::ERR_VALUE_NOT_NUMBER)?;
    if !value.is_finite() {
        return Err(strings::ERR_VALUE_NOT_FINITE);
    }
    Ok(Some(value))
}

fn parse_component_text(text: &str) -> Result<f64, &'static str> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(0.0);
    }
    let value = trimmed
        .parse::<f64>()
        .map_err(|_| strings::ERR_MUST_BE_NUMBER)?;
    if !value.is_finite() {
        return Err(strings::ERR_MUST_BE_FINITE_NUMBER);
    }
    Ok(value)
}

fn parse_optional_usize(text: &str) -> Result<Option<usize>, &'static str> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed
        .parse::<usize>()
        .map(Some)
        .map_err(|_| strings::ERR_NODE_NON_NEGATIVE_INTEGER)
}

fn parse_required_usize(text: &str) -> Result<usize, &'static str> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(strings::ERR_NODE_REQUIRED);
    }
    trimmed
        .parse::<usize>()
        .map_err(|_| strings::ERR_NODE_NON_NEGATIVE_INTEGER)
}

fn dirichlet_draft(index: usize, spec: &DirichletSpec) -> DirichletDraft {
    DirichletDraft {
        index,
        use_node: spec.node.is_some() && spec.group.is_none(),
        node_text: spec.node.map(|node| node.to_string()).unwrap_or_default(),
        value_text: spec
            .value
            .map(|value| value.to_string())
            .unwrap_or_else(|| "0".to_string()),
        node_parse_error: None,
        value_parse_error: None,
    }
}

fn traction_draft(index: usize, spec: &SurfaceTractionSpec) -> SurfaceTractionDraft {
    SurfaceTractionDraft {
        index,
        component_texts: [
            spec.traction[0].to_string(),
            spec.traction[1].to_string(),
            spec.traction[2].to_string(),
        ],
        parse_errors: [None, None, None],
    }
}

fn nodal_force_draft(index: usize, spec: &NodalForceSpec) -> NodalForceDraft {
    NodalForceDraft {
        index,
        node_text: spec.node.to_string(),
        node_parse_error: None,
        component_texts: [
            spec.force[0].to_string(),
            spec.force[1].to_string(),
            spec.force[2].to_string(),
        ],
        parse_errors: [None, None, None],
    }
}

fn reference_matches_target(reference: Option<&str>, name: Option<&str>, tag: i32) -> bool {
    let Some(reference) = reference else {
        return false;
    };
    name.is_some_and(|name| name == reference) || reference.trim().parse::<i32>().ok() == Some(tag)
}

fn axis_label(component: usize) -> String {
    match component {
        0 => "x".into(),
        1 => "y".into(),
        2 => "z".into(),
        other => format!("c{other}"),
    }
}

fn components_label(components: &[usize]) -> String {
    if components.is_empty() {
        return strings::ERR_NO_COMPONENTS.into();
    }
    components
        .iter()
        .map(|&component| axis_label(component))
        .collect::<Vec<_>>()
        .join(", ")
}

fn force_zero_out_of_plane(values: &mut [f64; 3]) -> bool {
    if values[2] == 0.0 {
        false
    } else {
        values[2] = 0.0;
        true
    }
}

fn component_list_changed(components: &mut Vec<usize>, component: usize, enabled: bool) -> bool {
    let before = components.clone();
    components.retain(|&existing| existing != component);
    if enabled {
        components.push(component);
        components.sort_unstable();
        components.dedup();
    }
    *components != before
}

impl AppState {
    pub(crate) fn sync_bc_draft(&mut self) {
        let selection = self.selection;
        let next = {
            let Some(project) = self.project.as_ref() else {
                self.bc_draft = None;
                return;
            };
            match selection {
                TreeSelection::Dirichlet(index) => project
                    .config
                    .dirichlet
                    .get(index)
                    .map(|spec| BcFormDraft::Dirichlet(dirichlet_draft(index, spec))),
                TreeSelection::SurfaceTraction(index) => project
                    .config
                    .surface_tractions
                    .get(index)
                    .map(|spec| BcFormDraft::SurfaceTraction(traction_draft(index, spec))),
                TreeSelection::NodalForce(index) => project
                    .config
                    .nodal_forces
                    .get(index)
                    .map(|spec| BcFormDraft::NodalForce(nodal_force_draft(index, spec))),
                _ => None,
            }
        };
        let keep_existing = match (selection, &self.bc_draft, &next) {
            (
                TreeSelection::Dirichlet(index),
                Some(BcFormDraft::Dirichlet(current)),
                Some(BcFormDraft::Dirichlet(_)),
            ) => current.index == index,
            (
                TreeSelection::SurfaceTraction(index),
                Some(BcFormDraft::SurfaceTraction(current)),
                Some(BcFormDraft::SurfaceTraction(_)),
            ) => current.index == index,
            (
                TreeSelection::NodalForce(index),
                Some(BcFormDraft::NodalForce(current)),
                Some(BcFormDraft::NodalForce(_)),
            ) => current.index == index,
            _ => false,
        };
        if !keep_existing {
            self.bc_draft = next;
        }
    }

    pub(crate) fn has_non_finite_bc_load_values(&self) -> bool {
        let Some(config) = self.project.as_ref().map(|project| &project.config) else {
            return false;
        };
        config
            .dirichlet
            .iter()
            .any(|spec| spec.value.is_some_and(|value| !value.is_finite()))
            || config
                .surface_tractions
                .iter()
                .any(|spec| spec.traction.iter().any(|value| !value.is_finite()))
            || config
                .nodal_forces
                .iter()
                .any(|spec| spec.force.iter().any(|value| !value.is_finite()))
            || config.body_force.iter().any(|value| !value.is_finite())
    }

    pub fn has_bc_parse_errors(&self) -> bool {
        match &self.bc_draft {
            Some(BcFormDraft::Dirichlet(draft)) => {
                draft.node_parse_error.is_some() || draft.value_parse_error.is_some()
            }
            Some(BcFormDraft::SurfaceTraction(draft)) => {
                draft.parse_errors.iter().any(Option::is_some)
            }
            Some(BcFormDraft::NodalForce(draft)) => {
                draft.node_parse_error.is_some() || draft.parse_errors.iter().any(Option::is_some)
            }
            None => false,
        }
    }

    pub fn physical_group_choices(&self, boundary_only: bool) -> Vec<PhysicalGroupChoice> {
        let Some(mesh) = self
            .project
            .as_ref()
            .and_then(|project| project.mesh.as_ref())
        else {
            return Vec::new();
        };
        let max_dim = mesh.dim.saturating_sub(1);
        let cached_descriptors = self.group_descriptors();
        let mut choices: Vec<PhysicalGroupChoice> = mesh
            .physical_groups
            .iter()
            .enumerate()
            .filter(|(_, group)| {
                if boundary_only {
                    group.dimension == max_dim
                } else {
                    group.dimension < mesh.dim
                }
            })
            .map(|(index, group)| {
                let (descriptor, label) = cached_descriptors.get(index).map_or_else(
                    || {
                        let descriptor = geometry_descriptor::geometry_descriptor(mesh, index);
                        let label = physical_group_label(group, &descriptor);
                        (descriptor, label)
                    },
                    |info| (info.descriptor.clone(), info.display_label.clone()),
                );
                PhysicalGroupChoice {
                    index,
                    dimension: group.dimension,
                    tag: group.tag,
                    name: group.name.clone(),
                    key: physical_group_key(group, &mesh.physical_groups),
                    label,
                    descriptor,
                }
            })
            .collect();
        choices.sort_by_key(|choice| {
            (
                choice.dimension != max_dim,
                std::cmp::Reverse(choice.dimension),
                choice.tag,
                choice.index,
            )
        });
        choices
    }

    pub fn dirichlet_group_choices(&self) -> Vec<PhysicalGroupChoice> {
        self.physical_group_choices(false)
    }

    pub fn surface_traction_group_choices(&self) -> Vec<PhysicalGroupChoice> {
        self.physical_group_choices(true)
    }

    fn group_highlight_index(&self, reference: Option<&str>, boundary_only: bool) -> Option<usize> {
        let reference = reference?;
        let choices = self.physical_group_choices(boundary_only);
        choices
            .iter()
            .find(|choice| {
                choice.name.as_deref() == Some(reference)
                    || choice.key == reference
                    || reference.trim().parse::<i32>().ok() == Some(choice.tag)
            })
            .map(|choice| choice.index)
    }

    pub(crate) fn bc_load_highlight(&self) -> Highlight {
        match self.selection {
            TreeSelection::Dirichlet(index) => {
                self.dirichlet_highlight(index).unwrap_or(Highlight::None)
            }
            TreeSelection::SurfaceTraction(index) => self
                .project
                .as_ref()
                .and_then(|project| project.config.surface_tractions.get(index))
                .and_then(|spec| self.group_highlight_index(Some(&spec.group), true))
                .map(Highlight::PhysicalGroup)
                .unwrap_or(Highlight::None),
            TreeSelection::NodalForce(index) => self
                .nodal_force_highlight(index)
                .map(Highlight::Node)
                .unwrap_or(Highlight::None),
            _ => Highlight::None,
        }
    }

    fn dirichlet_highlight(&self, index: usize) -> Option<Highlight> {
        let use_node = self.dirichlet_use_node(index);
        let spec = self
            .project
            .as_ref()
            .and_then(|project| project.config.dirichlet.get(index))?;
        if use_node {
            let node = spec.node?;
            let node_count = self
                .project
                .as_ref()?
                .mesh
                .as_ref()
                .map(|mesh| mesh.nodes.len())?;
            (node < node_count).then_some(Highlight::Node(node))
        } else {
            self.group_highlight_index(spec.group.as_deref(), false)
                .map(Highlight::PhysicalGroup)
        }
    }

    fn nodal_force_highlight(&self, index: usize) -> Option<usize> {
        let node = self.project.as_ref()?.config.nodal_forces.get(index)?.node;
        let node_count = self
            .project
            .as_ref()?
            .mesh
            .as_ref()
            .map(|mesh| mesh.nodes.len())?;
        (node < node_count).then_some(node)
    }

    pub fn highlighted_node(&self) -> Option<usize> {
        match self.selection {
            TreeSelection::Node(index) => Some(index),
            TreeSelection::Dirichlet(index) => match self.dirichlet_highlight(index) {
                Some(Highlight::Node(node)) => Some(node),
                _ => None,
            },
            TreeSelection::NodalForce(index) => self.nodal_force_highlight(index),
            TreeSelection::Results => self.probed_result_node,
            _ => None,
        }
    }

    pub fn add_dirichlet(&mut self) -> Option<usize> {
        if self.is_solving() {
            return None;
        }
        self.mesh_dim()?;
        let default_group = self
            .dirichlet_group_choices()
            .first()
            .map(|choice| choice.key.clone());
        let project = self.project.as_mut()?;
        let index = project.config.dirichlet.len();
        project.config.dirichlet.push(DirichletSpec {
            group: default_group,
            node: None,
            components: vec![0],
            value: None,
        });
        self.notify_model_changed();
        self.select(TreeSelection::Dirichlet(index));
        Some(index)
    }

    pub fn delete_dirichlet(&mut self, index: usize) -> bool {
        if self.is_solving() {
            return false;
        }
        let Some(project) = self.project.as_mut() else {
            return false;
        };
        if index >= project.config.dirichlet.len() {
            return false;
        }
        project.config.dirichlet.remove(index);
        self.notify_model_changed();
        self.adjust_selection_after_delete(index, TreeSelection::Dirichlet(0));
        true
    }

    pub fn set_dirichlet_group(&mut self, index: usize, group: Option<String>) {
        if self.is_solving() {
            return;
        }
        let normalized = group
            .map(|group| group.trim().to_string())
            .filter(|group| !group.is_empty());
        let changed = {
            let Some(project) = self.project.as_mut() else {
                return;
            };
            let Some(spec) = project.config.dirichlet.get_mut(index) else {
                return;
            };
            let changed = spec.group != normalized || spec.node.is_some();
            spec.group = normalized;
            spec.node = None;
            changed
        };
        if let Some(BcFormDraft::Dirichlet(draft)) = &mut self.bc_draft
            && draft.index == index
        {
            draft.use_node = false;
            draft.node_parse_error = None;
        }
        if changed {
            self.notify_model_changed();
        }
    }

    pub fn set_dirichlet_use_node(&mut self, index: usize, use_node: bool) {
        if self.is_solving() {
            return;
        }
        if use_node && self.is_picking_target() {
            self.cancel_target_pick();
        }
        let default_group = self
            .dirichlet_group_choices()
            .first()
            .map(|choice| choice.key.clone());
        let draft_node = match &self.bc_draft {
            Some(BcFormDraft::Dirichlet(draft)) if draft.index == index => {
                parse_optional_usize(&draft.node_text).ok().flatten()
            }
            _ => None,
        };
        let changed = {
            let Some(project) = self.project.as_mut() else {
                return;
            };
            let Some(spec) = project.config.dirichlet.get_mut(index) else {
                return;
            };
            let before = (spec.group.clone(), spec.node);
            if use_node {
                spec.group = None;
                spec.node = match draft_node {
                    Some(node) => Some(node),
                    None => Some(0),
                };
            } else {
                spec.node = None;
                if spec.group.is_none() {
                    spec.group = default_group;
                }
            }
            before != (spec.group.clone(), spec.node)
        };
        if let Some(BcFormDraft::Dirichlet(draft)) = &mut self.bc_draft
            && draft.index == index
        {
            draft.use_node = use_node;
            if use_node && draft_node.is_none() {
                draft.node_text = "0".into();
            }
            draft.node_parse_error = None;
        }
        if changed {
            self.notify_model_changed();
        }
    }

    pub fn set_dirichlet_node_text(&mut self, index: usize, text: impl Into<String>) {
        if self.is_solving() {
            return;
        }
        let text = text.into();
        let parsed = parse_optional_usize(&text);
        let changed = {
            let Some(project) = self.project.as_mut() else {
                return;
            };
            let Some(spec) = project.config.dirichlet.get_mut(index) else {
                return;
            };
            let before = (spec.group.clone(), spec.node);
            spec.group = None;
            match &parsed {
                Ok(node) => spec.node = *node,
                Err(_) => spec.node = None,
            }
            before != (spec.group.clone(), spec.node)
        };
        if let Some(BcFormDraft::Dirichlet(draft)) = &mut self.bc_draft
            && draft.index == index
        {
            draft.use_node = true;
            draft.node_text = text;
            draft.node_parse_error = parsed.err().map(str::to_string);
        }
        if changed {
            self.notify_model_changed();
        }
    }

    pub fn set_dirichlet_component(&mut self, index: usize, component: usize, enabled: bool) {
        if self.is_solving() {
            return;
        }
        let Some(mesh_dim) = self.mesh_dim() else {
            return;
        };
        if component >= mesh_dim {
            return;
        }
        let changed = {
            let Some(project) = self.project.as_mut() else {
                return;
            };
            let Some(spec) = project.config.dirichlet.get_mut(index) else {
                return;
            };
            let before = spec.components.clone();
            spec.components.retain(|&existing| existing < mesh_dim);
            component_list_changed(&mut spec.components, component, enabled);
            spec.components != before
        };
        if changed {
            self.notify_model_changed();
        }
    }

    pub fn set_dirichlet_value_text(&mut self, index: usize, text: impl Into<String>) {
        if self.is_solving() {
            return;
        }
        let text = text.into();
        let parsed = parse_optional_f64(&text);
        let changed = {
            let Some(project) = self.project.as_mut() else {
                return;
            };
            let Some(spec) = project.config.dirichlet.get_mut(index) else {
                return;
            };
            match &parsed {
                Ok(value) if spec.value != *value => {
                    spec.value = *value;
                    true
                }
                _ => false,
            }
        };
        if let Some(BcFormDraft::Dirichlet(draft)) = &mut self.bc_draft
            && draft.index == index
        {
            draft.value_text = text;
            draft.value_parse_error = parsed.err().map(str::to_string);
        }
        if changed {
            self.notify_model_changed();
        }
    }

    pub fn add_surface_traction(&mut self) -> Option<usize> {
        if self.is_solving() {
            return None;
        }
        self.mesh_dim()?;
        let default_group = self
            .surface_traction_group_choices()
            .first()
            .map(|choice| choice.key.clone())
            .unwrap_or_default();
        let project = self.project.as_mut()?;
        let index = project.config.surface_tractions.len();
        project.config.surface_tractions.push(SurfaceTractionSpec {
            group: default_group,
            traction: [0.0; 3],
        });
        self.notify_model_changed();
        self.select(TreeSelection::SurfaceTraction(index));
        Some(index)
    }

    pub fn delete_surface_traction(&mut self, index: usize) -> bool {
        if self.is_solving() {
            return false;
        }
        let Some(project) = self.project.as_mut() else {
            return false;
        };
        if index >= project.config.surface_tractions.len() {
            return false;
        }
        project.config.surface_tractions.remove(index);
        self.notify_model_changed();
        self.adjust_selection_after_delete(index, TreeSelection::SurfaceTraction(0));
        true
    }

    pub fn set_surface_traction_group(&mut self, index: usize, group: Option<String>) {
        if self.is_solving() {
            return;
        }
        let group = group
            .map(|group| group.trim().to_string())
            .unwrap_or_default();
        let changed = {
            let Some(project) = self.project.as_mut() else {
                return;
            };
            let Some(spec) = project.config.surface_tractions.get_mut(index) else {
                return;
            };
            if spec.group == group {
                false
            } else {
                spec.group = group;
                true
            }
        };
        if changed {
            self.notify_model_changed();
        }
    }

    pub fn set_surface_traction_component_text(
        &mut self,
        index: usize,
        component: usize,
        text: impl Into<String>,
    ) {
        if self.is_solving() {
            return;
        }
        let Some(mesh_dim) = self.mesh_dim() else {
            return;
        };
        if component >= 3 {
            return;
        }
        let text = text.into();
        if mesh_dim == 2 && component == 2 {
            let changed = self.force_zero_out_of_plane_traction(index);
            if let Some(BcFormDraft::SurfaceTraction(draft)) = &mut self.bc_draft
                && draft.index == index
            {
                draft.component_texts[2] = "0".into();
                draft.parse_errors[2] = None;
            }
            if changed {
                self.notify_model_changed();
            }
            return;
        }
        let parsed = parse_component_text(&text);
        let changed = {
            let Some(project) = self.project.as_mut() else {
                return;
            };
            let Some(spec) = project.config.surface_tractions.get_mut(index) else {
                return;
            };
            let before = spec.traction;
            if let Ok(value) = parsed {
                spec.traction[component] = value;
            }
            if mesh_dim == 2 {
                spec.traction[2] = 0.0;
            }
            before != spec.traction
        };
        if let Some(BcFormDraft::SurfaceTraction(draft)) = &mut self.bc_draft
            && draft.index == index
        {
            draft.component_texts[component] = text;
            draft.parse_errors[component] = parsed.err().map(str::to_string);
            if mesh_dim == 2 {
                draft.component_texts[2] = "0".into();
                draft.parse_errors[2] = None;
            }
        }
        if changed {
            self.notify_model_changed();
        }
    }

    fn force_zero_out_of_plane_traction(&mut self, index: usize) -> bool {
        let Some(project) = self.project.as_mut() else {
            return false;
        };
        let Some(spec) = project.config.surface_tractions.get_mut(index) else {
            return false;
        };
        force_zero_out_of_plane(&mut spec.traction)
    }

    pub fn add_nodal_force(&mut self) -> Option<usize> {
        if self.is_solving() {
            return None;
        }
        self.mesh_dim()?;
        let project = self.project.as_mut()?;
        let index = project.config.nodal_forces.len();
        project.config.nodal_forces.push(NodalForceSpec {
            node: 0,
            force: [0.0; 3],
        });
        self.notify_model_changed();
        self.select(TreeSelection::NodalForce(index));
        Some(index)
    }

    pub fn delete_nodal_force(&mut self, index: usize) -> bool {
        if self.is_solving() {
            return false;
        }
        let Some(project) = self.project.as_mut() else {
            return false;
        };
        if index >= project.config.nodal_forces.len() {
            return false;
        }
        project.config.nodal_forces.remove(index);
        self.notify_model_changed();
        self.adjust_selection_after_delete(index, TreeSelection::NodalForce(0));
        true
    }

    pub fn set_nodal_force_node_text(&mut self, index: usize, text: impl Into<String>) {
        if self.is_solving() {
            return;
        }
        let text = text.into();
        let parsed = parse_required_usize(&text);
        let changed = {
            let Some(project) = self.project.as_mut() else {
                return;
            };
            let Some(spec) = project.config.nodal_forces.get_mut(index) else {
                return;
            };
            if let Ok(node) = parsed
                && spec.node != node
            {
                spec.node = node;
                true
            } else {
                false
            }
        };
        if let Some(BcFormDraft::NodalForce(draft)) = &mut self.bc_draft
            && draft.index == index
        {
            draft.node_text = text;
            draft.node_parse_error = parsed.err().map(str::to_string);
        }
        if changed {
            self.notify_model_changed();
        }
    }

    pub fn set_nodal_force_component_text(
        &mut self,
        index: usize,
        component: usize,
        text: impl Into<String>,
    ) {
        if self.is_solving() {
            return;
        }
        let Some(mesh_dim) = self.mesh_dim() else {
            return;
        };
        if component >= 3 {
            return;
        }
        let text = text.into();
        if mesh_dim == 2 && component == 2 {
            let changed = self.force_zero_out_of_plane_nodal_force(index);
            if let Some(BcFormDraft::NodalForce(draft)) = &mut self.bc_draft
                && draft.index == index
            {
                draft.component_texts[2] = "0".into();
                draft.parse_errors[2] = None;
            }
            if changed {
                self.notify_model_changed();
            }
            return;
        }
        let parsed = parse_component_text(&text);
        let changed = {
            let Some(project) = self.project.as_mut() else {
                return;
            };
            let Some(spec) = project.config.nodal_forces.get_mut(index) else {
                return;
            };
            let before = spec.force;
            if let Ok(value) = parsed {
                spec.force[component] = value;
            }
            if mesh_dim == 2 {
                spec.force[2] = 0.0;
            }
            before != spec.force
        };
        if let Some(BcFormDraft::NodalForce(draft)) = &mut self.bc_draft
            && draft.index == index
        {
            draft.component_texts[component] = text;
            draft.parse_errors[component] = parsed.err().map(str::to_string);
            if mesh_dim == 2 {
                draft.component_texts[2] = "0".into();
                draft.parse_errors[2] = None;
            }
        }
        if changed {
            self.notify_model_changed();
        }
    }

    fn force_zero_out_of_plane_nodal_force(&mut self, index: usize) -> bool {
        let Some(project) = self.project.as_mut() else {
            return false;
        };
        let Some(spec) = project.config.nodal_forces.get_mut(index) else {
            return false;
        };
        force_zero_out_of_plane(&mut spec.force)
    }

    fn adjust_selection_after_delete(&mut self, deleted: usize, fallback: TreeSelection) {
        match self.selection {
            TreeSelection::Dirichlet(index) if matches!(fallback, TreeSelection::Dirichlet(_)) => {
                if index == deleted {
                    self.select(TreeSelection::Mesh);
                } else if index > deleted {
                    self.select(TreeSelection::Dirichlet(index - 1));
                }
            }
            TreeSelection::SurfaceTraction(index)
                if matches!(fallback, TreeSelection::SurfaceTraction(_)) =>
            {
                if index == deleted {
                    self.select(TreeSelection::Mesh);
                } else if index > deleted {
                    self.select(TreeSelection::SurfaceTraction(index - 1));
                }
            }
            TreeSelection::NodalForce(index)
                if matches!(fallback, TreeSelection::NodalForce(_)) =>
            {
                if index == deleted {
                    self.select(TreeSelection::Mesh);
                } else if index > deleted {
                    self.select(TreeSelection::NodalForce(index - 1));
                }
            }
            _ => {}
        }
    }

    pub fn dirichlet_use_node(&self, index: usize) -> bool {
        if let Some(BcFormDraft::Dirichlet(draft)) = &self.bc_draft
            && draft.index == index
        {
            return draft.use_node;
        }
        self.project
            .as_ref()
            .and_then(|project| project.config.dirichlet.get(index))
            .is_some_and(|spec| spec.node.is_some() && spec.group.is_none())
    }

    pub fn dirichlet_node_text(&self, index: usize) -> String {
        if let Some(BcFormDraft::Dirichlet(draft)) = &self.bc_draft
            && draft.index == index
        {
            return draft.node_text.clone();
        }
        self.project
            .as_ref()
            .and_then(|project| project.config.dirichlet.get(index))
            .and_then(|spec| spec.node)
            .map(|node| node.to_string())
            .unwrap_or_default()
    }

    pub fn dirichlet_value_text(&self, index: usize) -> String {
        if let Some(BcFormDraft::Dirichlet(draft)) = &self.bc_draft
            && draft.index == index
        {
            return draft.value_text.clone();
        }
        self.project
            .as_ref()
            .and_then(|project| project.config.dirichlet.get(index))
            .map(|spec| {
                spec.value
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "0".into())
            })
            .unwrap_or_else(|| "0".into())
    }

    pub fn surface_traction_component_text(&self, index: usize, component: usize) -> String {
        if let Some(BcFormDraft::SurfaceTraction(draft)) = &self.bc_draft
            && draft.index == index
            && let Some(text) = draft.component_texts.get(component)
        {
            return text.clone();
        }
        self.project
            .as_ref()
            .and_then(|project| project.config.surface_tractions.get(index))
            .and_then(|spec| spec.traction.get(component))
            .map(|value| value.to_string())
            .unwrap_or_else(|| "0".into())
    }

    pub fn nodal_force_node_text(&self, index: usize) -> String {
        if let Some(BcFormDraft::NodalForce(draft)) = &self.bc_draft
            && draft.index == index
        {
            return draft.node_text.clone();
        }
        self.project
            .as_ref()
            .and_then(|project| project.config.nodal_forces.get(index))
            .map(|spec| spec.node.to_string())
            .unwrap_or_else(|| "0".into())
    }

    pub fn nodal_force_component_text(&self, index: usize, component: usize) -> String {
        if let Some(BcFormDraft::NodalForce(draft)) = &self.bc_draft
            && draft.index == index
            && let Some(text) = draft.component_texts.get(component)
        {
            return text.clone();
        }
        self.project
            .as_ref()
            .and_then(|project| project.config.nodal_forces.get(index))
            .and_then(|spec| spec.force.get(component))
            .map(|value| value.to_string())
            .unwrap_or_else(|| "0".into())
    }

    pub fn dirichlet_summary(&self, index: usize) -> String {
        let Some(spec) = self
            .project
            .as_ref()
            .and_then(|project| project.config.dirichlet.get(index))
        else {
            return "Dirichlet".into();
        };
        let target = match (&spec.group, spec.node) {
            (Some(group), None) => group.clone(),
            (None, Some(node)) => format!("节点 {node}"),
            (Some(group), Some(node)) => format!("{group} + 节点 {node}"),
            (None, None) => strings::ERR_NO_TARGET.into(),
        };
        format!(
            "{target} · {} · {}",
            components_label(&spec.components),
            spec.value.unwrap_or(0.0)
        )
    }

    pub fn surface_traction_summary(&self, index: usize) -> String {
        let Some(spec) = self
            .project
            .as_ref()
            .and_then(|project| project.config.surface_tractions.get(index))
        else {
            return "Surface Traction".into();
        };
        let group = if spec.group.is_empty() {
            strings::ERR_NO_GROUP
        } else {
            spec.group.as_str()
        };
        format!(
            "{group} · [{}, {}, {}]",
            spec.traction[0], spec.traction[1], spec.traction[2]
        )
    }

    pub fn nodal_force_summary(&self, index: usize) -> String {
        let Some(spec) = self
            .project
            .as_ref()
            .and_then(|project| project.config.nodal_forces.get(index))
        else {
            return "Nodal Force".into();
        };
        format!(
            "节点 {} · [{}, {}, {}]",
            spec.node, spec.force[0], spec.force[1], spec.force[2]
        )
    }

    fn bc_load_issues(&self) -> Vec<ValidationIssue> {
        let Some(project) = self.project.as_ref() else {
            return Vec::new();
        };
        let Some(mesh) = project.mesh.as_ref() else {
            return Vec::new();
        };
        validate_bc_loads(mesh, &project.config)
    }

    pub fn dirichlet_errors(&self, index: usize) -> DirichletErrors {
        let mut errors = DirichletErrors::default();
        let Some(spec) = self
            .project
            .as_ref()
            .and_then(|project| project.config.dirichlet.get(index))
        else {
            return errors;
        };
        if let Some(BcFormDraft::Dirichlet(draft)) = &self.bc_draft
            && draft.index == index
        {
            if draft.use_node
                && let Some(error) = &draft.node_parse_error
            {
                push_error(&mut errors.node, error.clone());
            }
            if let Some(error) = &draft.value_parse_error {
                push_error(&mut errors.value, error.clone());
            }
        }
        for issue in self.bc_load_issues() {
            match &issue.target {
                ValidationTarget::Dirichlet {
                    index: issue_index, ..
                } if *issue_index == index => match issue.code {
                    ValidationCode::DirichletInvalidReference
                    | ValidationCode::DirichletGroupNotFound
                    | ValidationCode::DirichletGroupInvalidDimension => {
                        push_error(&mut errors.reference, issue.message.clone());
                    }
                    ValidationCode::DirichletNodeOutOfBounds => {
                        push_error(&mut errors.node, issue.message.clone());
                    }
                    ValidationCode::DirichletComponentsEmpty
                    | ValidationCode::DirichletComponentOutOfBounds => {
                        push_error(&mut errors.components, issue.message.clone());
                    }
                    ValidationCode::DirichletValueNotFinite => {
                        push_error(&mut errors.value, issue.message.clone());
                    }
                    _ => errors.other.push(issue.message.clone()),
                },
                ValidationTarget::PhysicalGroup { name, tag, .. }
                    if issue.code == ValidationCode::DirichletGroupInvalidDimension
                        && reference_matches_target(
                            spec.group.as_deref(),
                            name.as_deref(),
                            *tag,
                        ) =>
                {
                    push_error(&mut errors.reference, issue.message.clone());
                }
                ValidationTarget::Node { .. }
                    if issue.code == ValidationCode::DirichletConstraintConflict
                        && issue.message.starts_with(&format!("dirichlet[{index}] ")) =>
                {
                    errors.other.push(issue.message.clone());
                }
                _ => {}
            }
        }
        errors
    }

    pub fn surface_traction_errors(&self, index: usize) -> SurfaceTractionErrors {
        let mut errors = SurfaceTractionErrors::default();
        let Some(spec) = self
            .project
            .as_ref()
            .and_then(|project| project.config.surface_tractions.get(index))
        else {
            return errors;
        };
        let mesh_dim = self.mesh_dim().unwrap_or(3);
        if let Some(BcFormDraft::SurfaceTraction(draft)) = &self.bc_draft
            && draft.index == index
        {
            for component in 0..3 {
                if mesh_dim == 2 && component == 2 {
                    continue;
                }
                if let Some(error) = &draft.parse_errors[component] {
                    push_error(&mut errors.components[component], error.clone());
                }
            }
        }
        for issue in self.bc_load_issues() {
            match &issue.target {
                ValidationTarget::SurfaceTraction {
                    index: issue_index, ..
                } if *issue_index == index => match issue.code {
                    ValidationCode::SurfaceTractionGroupNotFound
                    | ValidationCode::SurfaceTractionGroupInvalidDimension => {
                        push_error(&mut errors.group, issue.message.clone());
                    }
                    ValidationCode::SurfaceTractionNotFinite
                    | ValidationCode::SurfaceTractionOutOfPlane => {
                        push_error(&mut errors.vector, issue.message.clone());
                    }
                    _ => errors.other.push(issue.message.clone()),
                },
                ValidationTarget::PhysicalGroup { name, tag, .. }
                    if issue.code == ValidationCode::SurfaceTractionGroupInvalidDimension
                        && reference_matches_target(Some(&spec.group), name.as_deref(), *tag) =>
                {
                    push_error(&mut errors.group, issue.message.clone());
                }
                _ => {}
            }
        }
        errors
    }

    pub fn nodal_force_errors(&self, index: usize) -> NodalForceErrors {
        let mut errors = NodalForceErrors::default();
        let Some(_spec) = self
            .project
            .as_ref()
            .and_then(|project| project.config.nodal_forces.get(index))
        else {
            return errors;
        };
        let mesh_dim = self.mesh_dim().unwrap_or(3);
        if let Some(BcFormDraft::NodalForce(draft)) = &self.bc_draft
            && draft.index == index
        {
            if let Some(error) = &draft.node_parse_error {
                push_error(&mut errors.node, error.clone());
            }
            for component in 0..3 {
                if mesh_dim == 2 && component == 2 {
                    continue;
                }
                if let Some(error) = &draft.parse_errors[component] {
                    push_error(&mut errors.components[component], error.clone());
                }
            }
        }
        for issue in self.bc_load_issues() {
            if let ValidationTarget::NodalForce {
                index: issue_index, ..
            } = &issue.target
                && *issue_index == index
            {
                match issue.code {
                    ValidationCode::NodalForceNodeOutOfBounds => {
                        push_error(&mut errors.node, issue.message.clone());
                    }
                    ValidationCode::NodalForceNotFinite | ValidationCode::NodalForceOutOfPlane => {
                        push_error(&mut errors.vector, issue.message.clone());
                    }
                    _ => errors.other.push(issue.message.clone()),
                }
            }
        }
        errors
    }

    pub fn body_force_errors(&self) -> Vec<String> {
        let mut errors = Vec::new();
        for issue in self.bc_load_issues() {
            if matches!(issue.target, ValidationTarget::BodyForce)
                && !errors.contains(&issue.message)
            {
                errors.push(issue.message);
            }
        }
        errors
    }
}

#[cfg(test)]
mod tests {
    use rust_fem::analysis::{AnalysisReport, AnalysisResult};
    use rust_fem::io::{CaseConfig, MaterialSpec};
    use rust_fem::material::ElasticityKind;
    use rust_fem::mesh::structured_quad;

    use super::*;
    use crate::app::{DiagnosticPhase, MaterialEditor, ProjectState, TreeSelection};
    use crate::gmsh::GmshConfig;
    use crate::jobs::InlineJobRunner;

    fn dummy_result() -> AnalysisResult {
        AnalysisResult {
            report: AnalysisReport {
                n_nodes: 0,
                n_elements: 0,
                n_total_dof: 0,
                n_free_dof: 0,
                relative_residual: 0.0,
                equilibrium_rel_error: 0.0,
                max_displacement_norm: 0.0,
                reaction_sum: [0.0; 3],
            },
            u_full: Vec::new(),
            reaction_forces: Vec::new(),
            nodal_von_mises: Vec::new(),
        }
    }

    #[test]
    fn physical_group_keys_disambiguate_duplicate_names_and_tags() {
        let groups = vec![
            PhysicalGroup {
                dimension: 1,
                tag: 1,
                name: Some("left".into()),
            },
            PhysicalGroup {
                dimension: 2,
                tag: 2,
                name: Some("left".into()),
            },
            PhysicalGroup {
                dimension: 1,
                tag: 3,
                name: None,
            },
            PhysicalGroup {
                dimension: 2,
                tag: 3,
                name: None,
            },
        ];
        assert_eq!(physical_group_key(&groups[0], &groups), "1");
        assert_eq!(physical_group_key(&groups[1], &groups), "2");
        assert_eq!(physical_group_key(&groups[2], &groups), "dim 1:tag 3");
        assert_eq!(physical_group_key(&groups[3], &groups), "dim 2:tag 3");
    }

    #[test]
    fn non_finite_config_blocks_save() {
        let mut state = AppState::with_job_runner_and_gmsh(
            Box::new(InlineJobRunner),
            GmshConfig::without_gmsh(),
        );
        let mesh = structured_quad(1, 1, 1.0, 1.0, false);
        let config = CaseConfig {
            mesh_path: std::path::PathBuf::from("mesh.msh"),
            material: MaterialSpec {
                model: rust_fem::material::MaterialModel::LinearElastic,
                youngs_modulus: 2.0e11,
                poisson_ratio: 0.3,
                kind: ElasticityKind::PlaneStress,
                yield_stress: None,
                hardening_modulus: None,
            },
            dirichlet: Vec::new(),
            surface_tractions: Vec::new(),
            nodal_forces: Vec::new(),
            body_force: [f64::NAN, 0.0, 0.0],
            output_vtu: None,
            output_json: None,
            nonlinear: None,
            fracture: None,
            shell: None,
            contact: None,
        };
        let case_path = std::env::temp_dir().join(format!(
            "rust-fem-nonfinite-save-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&case_path);
        state.project = Some(ProjectState {
            case_path: case_path.clone(),
            config,
            mesh: Some(mesh),
            metrics: None,
            group_descriptors: Vec::new(),
            dirty: false,
            analysis_result: None,
            result_stale: false,
        });
        assert!(!state.can_save());
        assert!(state.save().is_err());
        assert!(!case_path.exists());
    }

    #[test]
    fn solve_failure_clears_previously_stored_result() {
        let mut state = AppState::with_job_runner_and_gmsh(
            Box::new(InlineJobRunner),
            GmshConfig::without_gmsh(),
        );
        let mesh = structured_quad(1, 1, 1.0, 1.0, false);
        let config = CaseConfig {
            mesh_path: std::path::PathBuf::from("mesh.msh"),
            material: MaterialSpec {
                model: rust_fem::material::MaterialModel::LinearElastic,
                youngs_modulus: 2.0e11,
                poisson_ratio: 0.3,
                kind: ElasticityKind::PlaneStress,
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
            fracture: None,
            shell: None,
            contact: None,
        };
        state.material_editor = MaterialEditor::from_spec(&config.material);
        state.project = Some(ProjectState {
            case_path: std::path::PathBuf::from("case.json"),
            config,
            mesh: Some(mesh),
            metrics: None,
            group_descriptors: Vec::new(),
            dirty: false,
            analysis_result: Some(dummy_result()),
            result_stale: false,
        });
        state.select(TreeSelection::Mesh);
        assert!(state.solve());
        state.poll_jobs();
        assert!(!state.is_solving());
        assert!(state.project().unwrap().analysis_result().is_none());
        assert!(state.diagnostics().iter().any(|diagnostic| {
            diagnostic.phase == DiagnosticPhase::Solve
                && diagnostic.code.as_deref() == Some("SOLVE_MISSING_CONSTRAINT")
        }));
    }

    #[test]
    fn model_changes_clear_existing_analysis_result() {
        let mut state = AppState::with_job_runner_and_gmsh(
            Box::new(InlineJobRunner),
            GmshConfig::without_gmsh(),
        );
        let mesh = structured_quad(1, 1, 1.0, 1.0, false);
        let config = CaseConfig {
            mesh_path: std::path::PathBuf::from("mesh.msh"),
            material: MaterialSpec {
                model: rust_fem::material::MaterialModel::LinearElastic,
                youngs_modulus: 2.0e11,
                poisson_ratio: 0.3,
                kind: ElasticityKind::PlaneStress,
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
            fracture: None,
            shell: None,
            contact: None,
        };
        state.project = Some(ProjectState {
            case_path: std::path::PathBuf::from("case.json"),
            config,
            mesh: Some(mesh),
            metrics: None,
            group_descriptors: Vec::new(),
            dirty: false,
            analysis_result: Some(dummy_result()),
            result_stale: false,
        });
        state.select(TreeSelection::Mesh);
        assert!(state.project().unwrap().analysis_result().is_some());

        state.set_body_force_component(0, 1.0);
        assert!(state.project().unwrap().analysis_result().is_none());
        assert!(state.project().unwrap().is_dirty());

        state.project.as_mut().unwrap().analysis_result = Some(dummy_result());
        state.project.as_mut().unwrap().dirty = false;
        let _ = state.add_dirichlet();
        assert!(state.project().unwrap().analysis_result().is_none());
        assert!(state.project().unwrap().is_dirty());
    }
}
