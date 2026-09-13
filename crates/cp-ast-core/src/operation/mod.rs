//! High-level editing operations over an AST document.
//!
//! [`crate::operation::AstEngine`] owns both the structure and constraint arenas. Callers can
//! mutate documents by applying [`crate::operation::Action`] values, which keeps editor logic at
//! the domain level instead of editing arena nodes by hand.

/// User-facing edit actions.
pub mod action;
/// Validated numeric constraint drafts and expression composition.
pub mod constraint_edit;
mod constraint_ops;
/// Build domain actions from UI draft edits.
pub mod draft_action;
/// Engine that owns structure and constraint state.
pub mod engine;
/// Operation error and violation detail types.
pub mod error;
mod fill_hole;
mod multi_test_case;
mod node_ops;
/// Apply/preview result types.
pub mod result;
/// Action payload and constraint definition types.
pub mod types;

pub use action::Action;
pub use engine::AstEngine;
pub use error::{OperationError, ViolationDetail};
pub use result::{ApplyResult, PreviewResult};
pub use types::{ConstraintDef, ConstraintDefKind, FillContent, LengthSpec, SumBoundDef, VarType};
