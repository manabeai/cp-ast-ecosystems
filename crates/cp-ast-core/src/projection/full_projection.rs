//! Full projection: the main "View" function in the TEA architecture.
//!
//! `project_full()` returns everything the frontend needs to render the editor UI:
//! nodes, hotspots, constraints (drafts + completed), available variables, and completeness.

use std::collections::HashSet;

use super::api::ProjectionAPI;
use super::input_format::project_input_format;
use super::projection_impl::{axis_options, make_label, node_edit_projection};
use super::types::ExpressionOperationProjection;
use super::types::{
    CandidateField, CharSetChoiceProjection, CompletedConstraint, ConstraintEditProjection,
    ConstraintItem, ConstraintItemStatus, DraftConstraint, ExprCandidate, FullProjection,
    GenerationBlockerProjection, GenerationProjection, HoleCandidateDetail, Hotspot, HotspotAction,
    HotspotActionKind, HotspotDirection, InputSurfaceProjection, IntervalSliderProjection,
    IntervalStopProjection, ProjectedConstraints, ProjectedNode, StructureLine,
};
use crate::constraint::expression::format_expression;
use crate::constraint::{Constraint, ExpectedType, Expression};
use crate::operation::AstEngine;
use crate::structure::{NodeId, NodeKind, Reference};

const BELOW_CANDIDATES: &[&str] = &[
    "scalar",
    "array",
    "matrix",
    "repeat",
    "grid-template",
    "edge-list",
    "weighted-edge-list",
    "query-list",
    "multi-testcase",
];

const RIGHT_CANDIDATES: &[&str] = &["scalar", "array", "matrix"];

/// Produce the full UI projection from the current engine state.
#[must_use]
pub fn project_full(engine: &AstEngine) -> FullProjection {
    let input_format = project_input_format(engine);
    let input_surface = InputSurfaceProjection {
        name_helpers: ["N", "M", "H", "W", "A", "B", "S", "T", "Q"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        name_max_chars: 1,
        primitive_types: ["number", "string", "char"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        axis_options: axis_options(engine, None),
    };
    let nodes = engine.nodes();
    let structure_lines = generate_structure_lines(engine);
    let completeness = engine.completeness();
    let hotspots = generate_hotspots(engine);
    let constraints = generate_constraints(engine);
    let available_vars = collect_available_vars(engine);
    let generation = generation_projection(&nodes, &constraints, &available_vars);

    FullProjection {
        input_format,
        input_surface,
        nodes,
        structure_lines,
        hotspots,
        constraints,
        available_vars,
        completeness,
        generation,
    }
}

fn generation_projection(
    nodes: &[ProjectedNode],
    constraints: &ProjectedConstraints,
    available_vars: &[ExprCandidate],
) -> GenerationProjection {
    let mut blockers = Vec::new();

    if available_vars.is_empty() {
        blockers.push(GenerationBlockerProjection {
            kind: "empty_input".to_owned(),
            count: 1,
            target_ids: Vec::new(),
            target_names: Vec::new(),
        });
    }

    let holes = nodes.iter().filter(|node| node.is_hole).collect::<Vec<_>>();
    if !holes.is_empty() {
        blockers.push(GenerationBlockerProjection {
            kind: "structure".to_owned(),
            count: holes.len(),
            target_ids: holes.iter().map(|node| node.id).collect(),
            target_names: holes.iter().map(|node| node.label.clone()).collect(),
        });
    }

    if !constraints.drafts.is_empty() {
        let mut seen = HashSet::new();
        let mut target_ids = Vec::new();
        let mut target_names = Vec::new();
        for draft in &constraints.drafts {
            if seen.insert(draft.target_id) {
                target_ids.push(draft.target_id);
                target_names.push(draft.target_name.clone());
            }
        }
        blockers.push(GenerationBlockerProjection {
            kind: "constraints".to_owned(),
            count: constraints.drafts.len(),
            target_ids,
            target_names,
        });
    }

    GenerationProjection {
        can_generate: blockers.is_empty(),
        blockers,
    }
}

// ---------------------------------------------------------------------------
// Hotspot generation
// ---------------------------------------------------------------------------

fn generate_hotspots(engine: &AstEngine) -> Vec<Hotspot> {
    let mut hotspots = Vec::new();
    let below: Vec<String> = BELOW_CANDIDATES.iter().map(|s| (*s).to_owned()).collect();
    let right: Vec<String> = RIGHT_CANDIDATES.iter().map(|s| (*s).to_owned()).collect();
    let below_details = candidate_details(BELOW_CANDIDATES);
    let right_details = candidate_details(RIGHT_CANDIDATES);

    for node in engine.structure.iter() {
        match node.kind() {
            NodeKind::Sequence { children } => {
                hotspots.push(Hotspot {
                    parent_id: node.id(),
                    direction: HotspotDirection::Below,
                    candidates: below.clone(),
                    candidate_details: below_details.clone(),
                    action: HotspotAction {
                        kind: HotspotActionKind::AddSlotElement,
                        target_id: node.id(),
                        slot_name: Some("children".to_owned()),
                    },
                });
                push_right_for_last_inline_child(
                    engine,
                    children,
                    &right,
                    &right_details,
                    &mut hotspots,
                );
            }
            NodeKind::Repeat { body, .. } => {
                let hole = body.iter().copied().find(|&id| {
                    engine
                        .structure
                        .get(id)
                        .is_some_and(|n| matches!(n.kind(), NodeKind::Hole { .. }))
                });
                if let Some(hole_id) = hole {
                    hotspots.push(Hotspot {
                        parent_id: node.id(),
                        direction: HotspotDirection::Inside,
                        candidates: below.clone(),
                        candidate_details: below_details.clone(),
                        action: HotspotAction {
                            kind: HotspotActionKind::FillHole,
                            target_id: hole_id,
                            slot_name: None,
                        },
                    });
                } else {
                    hotspots.push(Hotspot {
                        parent_id: node.id(),
                        direction: HotspotDirection::Below,
                        candidates: below.clone(),
                        candidate_details: below_details.clone(),
                        action: HotspotAction {
                            kind: HotspotActionKind::AddSlotElement,
                            target_id: node.id(),
                            slot_name: Some("body".to_owned()),
                        },
                    });
                    push_right_for_last_inline_child(
                        engine,
                        body,
                        &right,
                        &right_details,
                        &mut hotspots,
                    );
                }
            }
            NodeKind::Choice { .. } => {
                hotspots.push(Hotspot {
                    parent_id: node.id(),
                    direction: HotspotDirection::Variant,
                    candidates: below.clone(),
                    candidate_details: below_details.clone(),
                    action: HotspotAction {
                        kind: HotspotActionKind::AddChoiceVariant,
                        target_id: node.id(),
                        slot_name: None,
                    },
                });
            }
            NodeKind::Tuple { elements } => {
                push_right_for_last_inline_child(
                    engine,
                    elements,
                    &right,
                    &right_details,
                    &mut hotspots,
                );
            }
            _ => {}
        }
    }

    hotspots
}

fn push_right_for_last_inline_child(
    engine: &AstEngine,
    children: &[NodeId],
    candidates: &[String],
    candidate_details: &[HoleCandidateDetail],
    hotspots: &mut Vec<Hotspot>,
) {
    let Some(child_id) = children.iter().rev().copied().find(|&id| {
        engine
            .structure
            .get(id)
            .is_some_and(|child| is_scalar_or_array(child.kind()))
    }) else {
        return;
    };

    hotspots.push(Hotspot {
        parent_id: child_id,
        direction: HotspotDirection::Right,
        candidates: candidates.to_vec(),
        candidate_details: candidate_details.to_vec(),
        action: HotspotAction {
            kind: HotspotActionKind::AddSibling,
            target_id: child_id,
            slot_name: None,
        },
    });
}

fn candidate_details(candidates: &[&str]) -> Vec<HoleCandidateDetail> {
    candidates
        .iter()
        .map(|candidate| HoleCandidateDetail {
            kind: (*candidate).to_owned(),
            label: candidate_label(candidate).to_owned(),
            fields: candidate_fields(candidate),
            commit_on_ready: candidate_commit_on_ready(candidate),
        })
        .collect()
}

fn candidate_label(candidate: &str) -> &'static str {
    match candidate {
        "scalar" => "Scalar",
        "array" => "Array",
        "matrix" => "Matrix",
        "repeat" => "Repeat",
        "grid-template" => "Grid",
        "edge-list" => "Edge List",
        "weighted-edge-list" => "Weighted Edge List",
        "query-list" => "Query List",
        "multi-testcase" => "Multi-Testcase",
        _ => "Unknown",
    }
}

fn candidate_fields(candidate: &str) -> Vec<CandidateField> {
    match candidate {
        "scalar" => vec![type_field(), name_field()],
        "array" => vec![type_field(), name_field(), length_field("length", "Length")],
        "matrix" => vec![
            type_field(),
            name_field(),
            length_field("rows", "Rows"),
            length_field("cols", "Cols"),
        ],
        "repeat" | "edge-list" => vec![count_field()],
        "grid-template" => vec![length_field("rows", "Rows"), length_field("cols", "Cols")],
        "weighted-edge-list" => vec![
            length_field("length", "Count"),
            CandidateField {
                name: "weight_name".to_owned(),
                field_type: "identifier".to_owned(),
                label: "Weight".to_owned(),
                required: true,
                options: None,
                default_value: Some("w".to_owned()),
            },
            type_field(),
        ],
        "query-list" | "multi-testcase" => vec![length_field("length", "Count")],
        _ => Vec::new(),
    }
}

fn candidate_commit_on_ready(candidate: &str) -> bool {
    matches!(
        candidate,
        "array" | "matrix" | "grid-template" | "query-list" | "multi-testcase"
    )
}

fn type_field() -> CandidateField {
    CandidateField {
        name: "type".to_owned(),
        field_type: "type".to_owned(),
        label: "Type".to_owned(),
        required: true,
        options: Some(vec![
            "number".to_owned(),
            "string".to_owned(),
            "char".to_owned(),
        ]),
        default_value: Some("number".to_owned()),
    }
}

fn name_field() -> CandidateField {
    CandidateField {
        name: "name".to_owned(),
        field_type: "identifier".to_owned(),
        label: "Name".to_owned(),
        required: true,
        options: None,
        default_value: None,
    }
}

fn length_field(name: &str, label: &str) -> CandidateField {
    CandidateField {
        name: name.to_owned(),
        field_type: "length".to_owned(),
        label: label.to_owned(),
        required: true,
        options: None,
        default_value: None,
    }
}

fn count_field() -> CandidateField {
    CandidateField {
        name: "count".to_owned(),
        field_type: "count_expr".to_owned(),
        label: "Count".to_owned(),
        required: true,
        options: None,
        default_value: None,
    }
}

fn generate_structure_lines(engine: &AstEngine) -> Vec<StructureLine> {
    let mut lines = Vec::new();
    let root_id = engine.structure.root();
    if let Some(root) = engine.structure.get(root_id) {
        match root.kind() {
            NodeKind::Sequence { children } => {
                for &child_id in children {
                    push_structure_lines(engine, child_id, 0, &mut lines);
                }
            }
            _ => push_structure_lines(engine, root_id, 0, &mut lines),
        }
    }
    lines
}

fn push_structure_lines(
    engine: &AstEngine,
    node_id: NodeId,
    depth: usize,
    lines: &mut Vec<StructureLine>,
) {
    let Some(node) = engine.structure.get(node_id) else {
        return;
    };

    match node.kind() {
        NodeKind::Tuple { elements } => {
            let nodes = elements
                .iter()
                .filter_map(|&id| projected_node(engine, id, depth))
                .collect::<Vec<_>>();
            if !nodes.is_empty() {
                lines.push(StructureLine { depth, nodes });
            }
        }
        NodeKind::Repeat { body, .. } => {
            if let Some(node) = projected_node(engine, node_id, depth) {
                lines.push(StructureLine {
                    depth,
                    nodes: vec![node],
                });
            }
            for &child_id in body {
                push_structure_lines(engine, child_id, depth + 1, lines);
            }
        }
        NodeKind::Sequence { children } => {
            for &child_id in children {
                push_structure_lines(engine, child_id, depth, lines);
            }
        }
        NodeKind::Section { header, body } => {
            if let Some(node) = projected_node(engine, node_id, depth) {
                lines.push(StructureLine {
                    depth,
                    nodes: vec![node],
                });
            }
            if let Some(header_id) = header {
                push_structure_lines(engine, *header_id, depth + 1, lines);
            }
            for &child_id in body {
                push_structure_lines(engine, child_id, depth + 1, lines);
            }
        }
        _ => {
            if let Some(node) = projected_node(engine, node_id, depth) {
                lines.push(StructureLine {
                    depth,
                    nodes: vec![node],
                });
            }
        }
    }
}

fn projected_node(engine: &AstEngine, node_id: NodeId, depth: usize) -> Option<ProjectedNode> {
    let node = engine.structure.get(node_id)?;
    Some(ProjectedNode {
        id: node_id,
        label: make_label(node.kind()),
        depth,
        is_hole: matches!(node.kind(), NodeKind::Hole { .. }),
        edit: node_edit_projection(engine, node_id),
    })
}

fn is_scalar_or_array(kind: &NodeKind) -> bool {
    matches!(
        kind,
        NodeKind::Scalar { .. } | NodeKind::Array { .. } | NodeKind::Matrix { .. }
    )
}

// ---------------------------------------------------------------------------
// Constraint projection
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotKind {
    Range,
    CharSet,
    StringLength,
    Other,
}

#[derive(Debug, Clone)]
struct CompletedRow {
    node_id: NodeId,
    node_name: String,
    kind: SlotKind,
    constraint: CompletedConstraint,
    edit: Option<ConstraintEditProjection>,
}

#[allow(clippy::too_many_lines)]
fn generate_constraints(engine: &AstEngine) -> ProjectedConstraints {
    let mut completed = Vec::new();
    let mut completed_rows = Vec::new();
    let mut used_completed = HashSet::new();

    for (cid, constraint) in engine.constraints.iter() {
        // TypeDecl constraints are internal bookkeeping — don't expose to the UI.
        if matches!(constraint, Constraint::TypeDecl { .. }) {
            // Still fall through to track nodes_with_range / nodes_with_charset
            // (TypeDecl won't match those arms, so just continue)
            continue;
        }

        let completed_constraint = CompletedConstraint {
            index: completed.len(),
            constraint_id: cid.value().to_string(),
            display: format_constraint_display(constraint, engine),
        };

        if let Some(node_id) = constraint_target_node_id(constraint) {
            let kind = constraint_slot_kind(constraint);
            completed_rows.push(CompletedRow {
                node_id,
                node_name: ref_to_name(&Reference::VariableRef(node_id), engine),
                kind,
                constraint: completed_constraint.clone(),
                edit: constraint_edit_projection(
                    constraint,
                    engine,
                    Some(completed_constraint.constraint_id.clone()),
                ),
            });
        }
        completed.push(completed_constraint);
    }

    let mut drafts = Vec::new();
    let mut items = Vec::new();
    for node in engine.structure.iter() {
        let node_id = node.id();
        match (node.kind(), expected_type(engine, node_id)) {
            (
                NodeKind::Scalar { name } | NodeKind::Array { name, .. },
                Some(ExpectedType::Int) | None,
            ) => {
                push_constraint_slot(
                    &completed_rows,
                    &mut used_completed,
                    &mut drafts,
                    &mut items,
                    node_id,
                    name.as_str(),
                    SlotKind::Range,
                    "? ≤ {name} ≤ ?",
                    "Range",
                );
            }
            (
                NodeKind::Scalar { name }
                | NodeKind::Array { name, .. }
                | NodeKind::Matrix { name, .. },
                Some(ExpectedType::Char),
            ) => {
                push_constraint_slot(
                    &completed_rows,
                    &mut used_completed,
                    &mut drafts,
                    &mut items,
                    node_id,
                    name.as_str(),
                    SlotKind::CharSet,
                    "charset({name}) = ?",
                    "CharSet",
                );
            }
            (
                NodeKind::Scalar { name }
                | NodeKind::Array { name, .. }
                | NodeKind::Matrix { name, .. },
                Some(ExpectedType::Str),
            ) => {
                push_constraint_slot(
                    &completed_rows,
                    &mut used_completed,
                    &mut drafts,
                    &mut items,
                    node_id,
                    name.as_str(),
                    SlotKind::CharSet,
                    "charset({name}) = ?",
                    "CharSet",
                );
                if matches!(node.kind(), NodeKind::Scalar { .. }) {
                    push_constraint_slot(
                        &completed_rows,
                        &mut used_completed,
                        &mut drafts,
                        &mut items,
                        node_id,
                        name.as_str(),
                        SlotKind::StringLength,
                        "? ≤ len({name}) ≤ ?",
                        "StringLength",
                    );
                }
            }
            _ => {}
        }
    }

    for row in &completed_rows {
        if used_completed.contains(&row.constraint.index) {
            continue;
        }
        items.push(ConstraintItem {
            index: items.len(),
            status: ConstraintItemStatus::Completed,
            target_id: row.node_id,
            target_name: row.node_name.clone(),
            display: row.constraint.display.clone(),
            template: None,
            constraint_id: Some(row.constraint.constraint_id.clone()),
            draft_index: None,
            completed_index: Some(row.constraint.index),
            edit: row.edit.clone(),
            expression_variables: Vec::new(),
        });
    }

    for item in &mut items {
        item.expression_variables = constraint_expression_candidates(engine, Some(item.target_id));
    }
    ProjectedConstraints {
        items,
        drafts,
        completed,
        sum_bound_targets: constraint_expression_candidates(engine, None),
        expression_operations: [
            ("add", "+"),
            ("subtract", "−"),
            ("multiply", "×"),
            ("divide", "÷"),
            ("power", "xʸ"),
            ("min", "min"),
            ("max", "max"),
        ]
        .into_iter()
        .map(|(value, label)| ExpressionOperationProjection {
            value: value.to_owned(),
            label: label.to_owned(),
        })
        .collect(),
    }
}

#[allow(clippy::too_many_arguments)]
fn push_constraint_slot(
    completed_rows: &[CompletedRow],
    used_completed: &mut HashSet<usize>,
    drafts: &mut Vec<DraftConstraint>,
    items: &mut Vec<ConstraintItem>,
    node_id: NodeId,
    node_name: &str,
    kind: SlotKind,
    draft_display_template: &str,
    template: &str,
) {
    if let Some(row) = completed_rows
        .iter()
        .find(|row| row.node_id == node_id && row.kind == kind)
    {
        let completed = &row.constraint;
        used_completed.insert(completed.index);
        items.push(ConstraintItem {
            index: items.len(),
            status: ConstraintItemStatus::Completed,
            target_id: node_id,
            target_name: node_name.to_owned(),
            display: completed.display.clone(),
            template: None,
            constraint_id: Some(completed.constraint_id.clone()),
            draft_index: None,
            completed_index: Some(completed.index),
            edit: row.edit.clone(),
            expression_variables: Vec::new(),
        });
        return;
    }

    let draft = DraftConstraint {
        index: drafts.len(),
        target_id: node_id,
        target_name: node_name.to_owned(),
        display: draft_display_template.replace("{name}", node_name),
        template: template.to_owned(),
    };
    drafts.push(draft.clone());
    items.push(ConstraintItem {
        index: items.len(),
        status: ConstraintItemStatus::Draft,
        target_id: node_id,
        target_name: node_name.to_owned(),
        display: draft.display,
        template: Some(draft.template),
        constraint_id: None,
        draft_index: Some(draft.index),
        completed_index: None,
        edit: draft_constraint_edit(template),
        expression_variables: Vec::new(),
    });
}

fn draft_constraint_edit(template: &str) -> Option<ConstraintEditProjection> {
    match template {
        "Range" => Some(ConstraintEditProjection::Range {
            lower: String::new(),
            upper: String::new(),
            constraint_id: None,
            slider: interval_slider("", ""),
        }),
        "CharSet" => Some(ConstraintEditProjection::CharSet {
            charset: crate::constraint::CharSetSpec::LowerAlpha,
            constraint_id: None,
            choices: charset_choices(),
        }),
        "StringLength" => Some(ConstraintEditProjection::StringLength {
            min: String::new(),
            max: String::new(),
            constraint_id: None,
            slider: interval_slider("", ""),
        }),
        _ => None,
    }
}

fn constraint_edit_projection(
    constraint: &Constraint,
    engine: &AstEngine,
    constraint_id: Option<String>,
) -> Option<ConstraintEditProjection> {
    match constraint {
        Constraint::Range { lower, upper, .. } => Some(ConstraintEditProjection::Range {
            lower: format_expr_with_names(lower, engine),
            upper: format_expr_with_names(upper, engine),
            constraint_id,
            slider: interval_slider(
                &format_expr_with_names(lower, engine),
                &format_expr_with_names(upper, engine),
            ),
        }),
        Constraint::CharSet { charset, .. } => Some(ConstraintEditProjection::CharSet {
            charset: charset.clone(),
            constraint_id,
            choices: charset_choices(),
        }),
        Constraint::StringLength { min, max, .. } => Some(ConstraintEditProjection::StringLength {
            min: format_expr_with_names(min, engine),
            max: format_expr_with_names(max, engine),
            constraint_id,
            slider: interval_slider(
                &format_expr_with_names(min, engine),
                &format_expr_with_names(max, engine),
            ),
        }),
        Constraint::SumBound { upper, .. } => Some(ConstraintEditProjection::SumBound {
            upper: format_expr_with_names(upper, engine),
            constraint_id,
        }),
        _ => None,
    }
}

fn interval_slider(lower: &str, upper: &str) -> IntervalSliderProjection {
    const STOPS: [(&str, &str); 17] = [
        ("-1000000000", "−10⁹"),
        ("-1000000", "−10⁶"),
        ("-100000", "−10⁵"),
        ("-1000", "−10³"),
        ("-100", "−100"),
        ("-10", "−10"),
        ("-1", "−1"),
        ("0", "0"),
        ("1", "1"),
        ("10", "10"),
        ("100", "100"),
        ("1000", "10³"),
        ("10000", "10⁴"),
        ("100000", "10⁵"),
        ("1000000", "10⁶"),
        ("100000000", "10⁸"),
        ("1000000000", "10⁹"),
    ];
    let stops = STOPS
        .iter()
        .map(|(value, label)| IntervalStopProjection {
            value: (*value).to_owned(),
            label: (*label).to_owned(),
        })
        .collect::<Vec<_>>();
    let lower_index = STOPS
        .iter()
        .position(|(value, _)| *value == lower)
        .unwrap_or(8);
    let upper_index = STOPS
        .iter()
        .position(|(value, _)| *value == upper)
        .unwrap_or(10);
    IntervalSliderProjection {
        enabled: (lower.is_empty() || lower.parse::<i64>().is_ok())
            && (upper.is_empty() || upper.parse::<i64>().is_ok()),
        stops,
        lower_index,
        upper_index,
    }
}

fn charset_choices() -> Vec<CharSetChoiceProjection> {
    [
        ("LowerAlpha", "a–z"),
        ("UpperAlpha", "A–Z"),
        ("Alpha", "a–z A–Z"),
        ("Digit", "0–9"),
        ("AlphaNumeric", "a–z A–Z 0–9"),
        ("Custom", "+"),
    ]
    .into_iter()
    .map(|(value, preview)| CharSetChoiceProjection {
        value: value.to_owned(),
        preview: preview.to_owned(),
    })
    .collect()
}

fn expected_type(engine: &AstEngine, node_id: NodeId) -> Option<ExpectedType> {
    let ids = engine.constraints.for_node(node_id);
    for cid in &ids {
        if let Some(Constraint::TypeDecl { expected, .. }) = engine.constraints.get(*cid) {
            return Some(expected.clone());
        }
    }
    None
}

fn constraint_target_node_id(constraint: &Constraint) -> Option<NodeId> {
    match constraint {
        Constraint::Range { target, .. }
        | Constraint::TypeDecl { target, .. }
        | Constraint::LengthRelation { target, .. }
        | Constraint::Distinct {
            elements: target, ..
        }
        | Constraint::Property { target, .. }
        | Constraint::SumBound {
            variable: target, ..
        }
        | Constraint::Sorted {
            elements: target, ..
        }
        | Constraint::CharSet { target, .. }
        | Constraint::StringLength { target, .. }
        | Constraint::RenderHint { target, .. } => ref_to_node_id(target),
        Constraint::Relation { .. } | Constraint::Guarantee { .. } => None,
    }
}

fn constraint_slot_kind(constraint: &Constraint) -> SlotKind {
    match constraint {
        Constraint::Range { .. } => SlotKind::Range,
        Constraint::CharSet { .. } => SlotKind::CharSet,
        Constraint::StringLength { .. } => SlotKind::StringLength,
        _ => SlotKind::Other,
    }
}

// ---------------------------------------------------------------------------
// Available variables
// ---------------------------------------------------------------------------

fn collect_available_vars(engine: &AstEngine) -> Vec<ExprCandidate> {
    let mut vars = Vec::new();
    for node in engine.structure.iter() {
        let (name, node_kind) = match node.kind() {
            NodeKind::Scalar { name } => (Some(name), "scalar"),
            NodeKind::Array { name, .. } => (Some(name), "array"),
            NodeKind::Matrix { name, .. } => (Some(name), "matrix"),
            _ => (None, "other"),
        };
        if let Some(name) = name {
            let value_type = expected_type(engine, node.id())
                .map_or("number", |typ| match typ {
                    ExpectedType::Int => "number",
                    ExpectedType::Str => "string",
                    ExpectedType::Char => "char",
                })
                .to_owned();
            vars.push(ExprCandidate {
                name: name.as_str().to_owned(),
                node_id: node.id(),
                value_type,
                node_kind: node_kind.to_owned(),
            });
        }
    }
    vars
}

/// Scalar numeric references accepted by bound editors. Collections and the
/// constraint's own target cannot stand for a numeric bound.
#[must_use]
pub fn constraint_expression_candidates(
    engine: &AstEngine,
    target: Option<NodeId>,
) -> Vec<ExprCandidate> {
    let graph = crate::sample::DependencyGraph::build(engine);
    let scopes = expression_scopes(engine);
    collect_available_vars(engine)
        .into_iter()
        .filter(|candidate| {
            candidate.value_type == "number"
                && candidate.node_kind == "scalar"
                && Some(candidate.node_id) != target
                && target.is_none_or(|target| {
                    let candidate_scope = scopes
                        .get(&candidate.node_id)
                        .map_or(&[][..], Vec::as_slice);
                    let target_scope = scopes.get(&target).map_or(&[][..], Vec::as_slice);
                    target_scope.starts_with(candidate_scope)
                        && !depends_on(&graph, candidate.node_id, target)
                })
        })
        .collect()
}

fn depends_on(graph: &crate::sample::DependencyGraph, node: NodeId, target: NodeId) -> bool {
    let mut pending = vec![node];
    let mut seen = HashSet::new();
    while let Some(node) = pending.pop() {
        if node == target {
            return true;
        }
        if seen.insert(node) {
            pending.extend(graph.dependencies_of(node));
        }
    }
    false
}

fn expression_scopes(
    engine: &AstEngine,
) -> std::collections::HashMap<NodeId, Vec<(NodeId, usize)>> {
    let mut scopes = std::collections::HashMap::new();
    let mut pending = vec![(engine.structure.root(), Vec::new())];
    while let Some((id, scope)) = pending.pop() {
        if scopes.contains_key(&id) {
            continue;
        }
        scopes.insert(id, scope.clone());
        if let Some(node) = engine.structure.get(id) {
            if let NodeKind::Choice { variants, .. } = node.kind() {
                for (index, (_, children)) in variants.iter().enumerate() {
                    let mut branch = scope.clone();
                    branch.push((id, index));
                    pending.extend(children.iter().map(|child| (*child, branch.clone())));
                }
            } else {
                let mut scope = scope;
                if matches!(node.kind(), NodeKind::Repeat { .. }) {
                    scope.push((id, 0));
                }
                pending.extend(
                    engine
                        .children(id)
                        .into_iter()
                        .map(|entry| (entry.child, scope.clone())),
                );
            }
        }
    }
    scopes
}

// ---------------------------------------------------------------------------
// Display helpers
// ---------------------------------------------------------------------------

fn format_constraint_display(constraint: &Constraint, engine: &AstEngine) -> String {
    match constraint {
        Constraint::Range {
            target,
            lower,
            upper,
        } => {
            let name = ref_to_name(target, engine);
            format!(
                "{} ≤ {} ≤ {}",
                format_expr_with_names(lower, engine),
                name,
                format_expr_with_names(upper, engine)
            )
        }
        Constraint::TypeDecl { target, expected } => {
            let name = ref_to_name(target, engine);
            let type_str = match expected {
                ExpectedType::Int => "int",
                ExpectedType::Str => "string",
                ExpectedType::Char => "char",
            };
            format!("{name}: {type_str}")
        }
        Constraint::Property { tag, .. } => format!("{tag:?}"),
        Constraint::SumBound { variable, upper } => {
            let name = ref_to_name(variable, engine);
            format!("Σ{} ≤ {}", name, format_expr_with_names(upper, engine))
        }
        Constraint::CharSet { target, charset } => {
            let name = ref_to_name(target, engine);
            format!("charset({name}) = {charset}")
        }
        Constraint::LengthRelation { target, length, .. } => {
            let name = ref_to_name(target, engine);
            format!("len({name}) = {}", format_expr_simple(length))
        }
        Constraint::Relation { lhs, op, rhs } => {
            format!(
                "{} {op:?} {}",
                format_expr_simple(lhs),
                format_expr_simple(rhs)
            )
        }
        Constraint::Distinct { elements, unit } => {
            let name = ref_to_name(elements, engine);
            format!("distinct({name}, {unit:?})")
        }
        Constraint::Sorted { elements, order } => {
            let name = ref_to_name(elements, engine);
            format!("sorted({name}, {order:?})")
        }
        Constraint::Guarantee { description, .. } => format!("guarantee: {description}"),
        Constraint::StringLength { target, min, max } => {
            let name = ref_to_name(target, engine);
            format!(
                "{} ≤ len({name}) ≤ {}",
                format_expr_with_names(min, engine),
                format_expr_with_names(max, engine)
            )
        }
        Constraint::RenderHint { hint, .. } => format!("hint: {hint:?}"),
    }
}

fn ref_to_name(reference: &Reference, engine: &AstEngine) -> String {
    match reference {
        Reference::VariableRef(node_id) => engine.structure.get(*node_id).map_or_else(
            || format!("?node({node_id:?})"),
            |node| match node.kind() {
                NodeKind::Scalar { name }
                | NodeKind::Array { name, .. }
                | NodeKind::Matrix { name, .. } => name.as_str().to_owned(),
                other => format!("{other:?}"),
            },
        ),
        Reference::Unresolved(ident) => ident.as_str().to_owned(),
        Reference::IndexedRef { .. } => format!("{reference:?}"),
    }
}

fn ref_to_node_id(reference: &Reference) -> Option<NodeId> {
    match reference {
        Reference::VariableRef(id) | Reference::IndexedRef { target: id, .. } => Some(*id),
        Reference::Unresolved(_) => None,
    }
}

fn format_expr_simple(expr: &Expression) -> String {
    match expr {
        Expression::Lit(n) => n.to_string(),
        Expression::Var(r) => match r {
            Reference::Unresolved(ident) => ident.as_str().to_owned(),
            Reference::VariableRef(id) => format!("var({id:?})"),
            Reference::IndexedRef { .. } => format!("{r:?}"),
        },
        Expression::BinOp { op, lhs, rhs } => {
            format!(
                "({} {op:?} {})",
                format_expr_simple(lhs),
                format_expr_simple(rhs)
            )
        }
        Expression::Pow { base, exp } => {
            format!(
                "({} ^ {})",
                format_expr_simple(base),
                format_expr_simple(exp)
            )
        }
        Expression::FnCall { name, args } => {
            let arg_strs: Vec<_> = args.iter().map(format_expr_simple).collect();
            format!("{}({})", name.as_str(), arg_strs.join(", "))
        }
    }
}

fn format_expr_with_names(expr: &Expression, engine: &AstEngine) -> String {
    format_expression(expr, &|reference| ref_to_name(reference, engine))
}
