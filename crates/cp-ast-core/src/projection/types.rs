use serde::Serialize;

use crate::structure::NodeId;

/// A node projected for UI display with depth and metadata.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProjectedNode {
    pub id: NodeId,
    pub label: String,
    pub depth: usize,
    pub is_hole: bool,
    pub edit: Option<NodeEditProjection>,
}

/// Semantic edit metadata for a projected structure node.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NodeEditProjection {
    pub kind: String,
    pub name: String,
    pub value_type: String,
    pub base_type: String,
    pub length_expr: Option<String>,
    pub allowed_kinds: Vec<String>,
    pub allowed_types: Vec<String>,
    pub horizontal: AxisEditProjection,
    pub vertical: AxisEditProjection,
    pub remove: Option<RemoveNodeProjection>,
}

/// One repeat axis in the primitive × horizontal × vertical editor model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AxisEditProjection {
    pub mode: String,
    pub length_expr: Option<String>,
    pub options: Vec<AxisOptionProjection>,
}

/// One legal scalar variable reference for a repeat axis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AxisOptionProjection {
    pub value: String,
    pub label: String,
    pub node_id: NodeId,
}

/// Domain-projected options shared by direct primitive × axis editors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InputSurfaceProjection {
    pub name_helpers: Vec<String>,
    pub name_max_chars: usize,
    pub primitive_types: Vec<String>,
    pub axis_options: Vec<AxisOptionProjection>,
}

/// Declarative route for removing a node from its parent slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RemoveNodeProjection {
    pub parent_id: NodeId,
    pub slot_name: String,
    pub child_id: NodeId,
}

/// A named slot entry representing a child relationship.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlotEntry {
    pub name: String,
    pub child: NodeId,
}

/// Detailed information about a node including constraints.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NodeDetail {
    pub id: NodeId,
    pub kind_label: String,
    pub constraints: Vec<String>, // human-readable
}

/// Types of candidates that can fill a hole node.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum CandidateKind {
    IntroduceScalar { suggested_names: Vec<String> },
    IntroduceArray { suggested_names: Vec<String> },
    IntroduceMatrix,
    IntroduceSection,
}

/// An action that can be performed on the AST.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AvailableAction {
    pub target: NodeId,
    pub description: String,
}

/// Reason why a node cannot be edited.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum NotEditableReason {
    HasDependents { dependents: Vec<NodeId> },
    IsRoot,
}

/// Summary of AST completeness and satisfaction status.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CompletenessSummary {
    pub total_holes: usize,
    pub filled_slots: usize,
    pub unsatisfied_constraints: usize,
    pub is_complete: bool,
}

/// Rich projection of the entire AST for the editor UI.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FullProjection {
    pub input_format: InputFormatProjection,
    pub input_surface: InputSurfaceProjection,
    pub nodes: Vec<ProjectedNode>,
    pub structure_lines: Vec<StructureLine>,
    pub hotspots: Vec<Hotspot>,
    pub constraints: ProjectedConstraints,
    pub available_vars: Vec<ExprCandidate>,
    pub completeness: CompletenessSummary,
    pub generation: GenerationProjection,
}

/// Whether the current document can generate and the exact recovery routes when it cannot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GenerationProjection {
    pub can_generate: bool,
    pub blockers: Vec<GenerationBlockerProjection>,
}

/// One grouped reason that blocks sample generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GenerationBlockerProjection {
    pub kind: String,
    pub count: usize,
    pub target_ids: Vec<NodeId>,
    pub target_names: Vec<String>,
}

/// Competitive-programming input notation projected as editable TeX rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InputFormatProjection {
    pub lines: Vec<InputFormatLineProjection>,
}

/// One physical stdin row. TeX node fragments carry `data-node-id` annotations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InputFormatLineProjection {
    pub depth: usize,
    pub tex: String,
    pub node_ids: Vec<NodeId>,
}

/// A display row in the Structure pane.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StructureLine {
    pub depth: usize,
    pub nodes: Vec<ProjectedNode>,
}

/// Projected constraints split into draft and completed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProjectedConstraints {
    pub items: Vec<ConstraintItem>,
    pub drafts: Vec<DraftConstraint>,
    pub completed: Vec<CompletedConstraint>,
    pub sum_bound_targets: Vec<ExprCandidate>,
    pub expression_operations: Vec<ExpressionOperationProjection>,
}

/// A supported operation for composing a numeric bound.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct ExpressionOperationProjection {
    pub value: String,
    pub label: String,
}

/// A stable display row for the Constraint pane.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConstraintItem {
    pub index: usize,
    pub status: ConstraintItemStatus,
    pub target_id: NodeId,
    pub target_name: String,
    pub display: String,
    pub template: Option<String>,
    pub constraint_id: Option<String>,
    pub draft_index: Option<usize>,
    pub completed_index: Option<usize>,
    pub edit: Option<ConstraintEditProjection>,
    pub expression_variables: Vec<ExprCandidate>,
}

/// Structured edit state for a constraint row.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind")]
pub enum ConstraintEditProjection {
    Range {
        lower: String,
        upper: String,
        constraint_id: Option<String>,
        slider: IntervalSliderProjection,
    },
    CharSet {
        charset: crate::constraint::CharSetSpec,
        constraint_id: Option<String>,
        choices: Vec<CharSetChoiceProjection>,
    },
    StringLength {
        min: String,
        max: String,
        constraint_id: Option<String>,
        slider: IntervalSliderProjection,
    },
    SumBound {
        upper: String,
        constraint_id: Option<String>,
    },
}

/// Discrete interval scale for a two-thumb constraint slider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IntervalSliderProjection {
    pub enabled: bool,
    pub stops: Vec<IntervalStopProjection>,
    pub lower_index: usize,
    pub upper_index: usize,
}

/// Exact value and compact visual label for one slider stop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IntervalStopProjection {
    pub value: String,
    pub label: String,
}

/// One semantic character-set option rendered as a compact glyph sample.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CharSetChoiceProjection {
    pub value: String,
    pub preview: String,
}

/// Whether a projected constraint row is still draft or already completed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConstraintItemStatus {
    Draft,
    Completed,
}

/// An insertion point in the UI.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hotspot {
    pub parent_id: NodeId,
    pub direction: HotspotDirection,
    pub candidates: Vec<String>,
    pub candidate_details: Vec<HoleCandidateDetail>,
    pub action: HotspotAction,
}

/// Declarative action routing for a hotspot.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HotspotAction {
    pub kind: HotspotActionKind,
    pub target_id: NodeId,
    pub slot_name: Option<String>,
}

/// Which high-level action a hotspot should dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HotspotActionKind {
    AddSlotElement,
    AddSibling,
    FillHole,
    AddChoiceVariant,
}

/// Direction of a hotspot insertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HotspotDirection {
    Below,
    Right,
    Inside,
    Variant,
}

/// An unfilled constraint generated on-the-fly by projection.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DraftConstraint {
    pub index: usize,
    pub target_id: NodeId,
    pub target_name: String,
    pub display: String,
    pub template: String,
}

/// A fully specified constraint from the AST.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CompletedConstraint {
    pub index: usize,
    pub constraint_id: String,
    pub display: String,
}

/// A variable available for use in expressions.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExprCandidate {
    pub name: String,
    pub node_id: NodeId,
    pub value_type: String,
    pub node_kind: String,
}

/// Detailed candidate info for hole filling.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HoleCandidateDetail {
    pub kind: String,
    pub label: String,
    pub fields: Vec<CandidateField>,
    pub commit_on_ready: bool,
}

/// A field required to complete a candidate fill.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CandidateField {
    pub name: String,
    pub field_type: String,
    pub label: String,
    pub required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_value: Option<String>,
}
