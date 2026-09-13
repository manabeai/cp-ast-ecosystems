use crate::constraint::Expression;
use crate::operation::AstEngine;
use crate::render_tex::TexWarning;
use crate::render_tex::tex_helpers::{expression_to_tex, ident_to_tex, reference_to_tex};
use crate::structure::{Literal, NodeId, NodeKind};

use super::types::{InputFormatLineProjection, InputFormatProjection};

/// Project the AST into physical stdin rows with clickable TeX fragments.
#[must_use]
pub(super) fn project_input_format(engine: &AstEngine) -> InputFormatProjection {
    let mut lines = Vec::new();
    push_node(engine, engine.structure.root(), 0, &mut lines);
    InputFormatProjection { lines }
}

fn push_node(
    engine: &AstEngine,
    node_id: NodeId,
    depth: usize,
    lines: &mut Vec<InputFormatLineProjection>,
) {
    let Some(node) = engine.structure.get(node_id) else {
        return;
    };

    match node.kind() {
        NodeKind::Scalar { name } => push_line(
            lines,
            depth,
            annotate(engine, node_id, &ident_to_tex(name)),
            vec![node_id],
        ),
        NodeKind::Array { name, length } => {
            let mut warnings = Vec::<TexWarning>::new();
            let name = ident_to_tex(name);
            let length = expression_to_tex(engine, length, &mut warnings);
            let tex = format!("{name}_1 \\; {name}_2 \\; \\cdots \\; {name}_{{{length}}}");
            push_line(lines, depth, annotate(engine, node_id, &tex), vec![node_id]);
        }
        NodeKind::Matrix { name, rows, cols } => {
            let mut warnings = Vec::<TexWarning>::new();
            let name = ident_to_tex(name);
            let rows = reference_to_tex(engine, rows, &mut warnings);
            let cols = reference_to_tex(engine, cols, &mut warnings);
            for row in ["1", "2"] {
                let tex = matrix_row(&name, row, &cols);
                push_line(lines, depth, annotate(engine, node_id, &tex), vec![node_id]);
            }
            push_line(lines, depth, "\\vdots".to_owned(), Vec::new());
            let tex = matrix_row(&name, &rows, &cols);
            push_line(lines, depth, annotate(engine, node_id, &tex), vec![node_id]);
        }
        NodeKind::Tuple { elements } => {
            if let Some((tex, node_ids)) = inline_nodes(engine, elements, None) {
                push_line(lines, depth, tex, node_ids);
            }
        }
        NodeKind::Repeat { count, body, .. } => push_repeat(engine, count, body, depth, lines),
        NodeKind::Section { header, body } => {
            if let Some(header) = header {
                push_node(engine, *header, depth, lines);
            }
            for child in body {
                push_node(engine, *child, depth, lines);
            }
        }
        NodeKind::Sequence { children } => {
            for child in children {
                push_node(engine, *child, depth, lines);
            }
        }
        NodeKind::Choice { variants, .. } => {
            for (tag, children) in variants {
                if let Some((mut tex, node_ids)) = inline_nodes(engine, children, None) {
                    let tag = match tag {
                        Literal::IntLit(value) => value.to_string(),
                        Literal::StrLit(value) => format!("\\mathrm{{{value}}}"),
                    };
                    tex.push_str(" \\quad [ ");
                    tex.push_str(&tag);
                    tex.push_str(" ]");
                    push_line(lines, depth, tex, node_ids);
                }
            }
        }
        NodeKind::Hole { .. } => {}
    }
}

fn push_repeat(
    engine: &AstEngine,
    count: &Expression,
    body: &[NodeId],
    depth: usize,
    lines: &mut Vec<InputFormatLineProjection>,
) {
    let mut warnings = Vec::<TexWarning>::new();
    let count = expression_to_tex(engine, count, &mut warnings);
    if body.len() == 1 {
        let Some(body_node) = engine.structure.get(body[0]) else {
            return;
        };
        let inline_body = match body_node.kind() {
            NodeKind::Scalar { .. } => Some(body),
            NodeKind::Tuple { elements } => Some(elements.as_slice()),
            _ => None,
        };
        if let Some(inline_body) = inline_body {
            for row in ["1", "2"] {
                if let Some((tex, node_ids)) = inline_nodes(engine, inline_body, Some(row)) {
                    push_line(lines, depth, tex, node_ids);
                }
            }
            push_line(lines, depth, "\\vdots".to_owned(), Vec::new());
            if let Some((tex, node_ids)) = inline_nodes(engine, inline_body, Some(&count)) {
                push_line(lines, depth, tex, node_ids);
            }
            return;
        }
    }
    for child in body {
        push_node(engine, *child, depth + 1, lines);
    }
}

fn inline_nodes(
    engine: &AstEngine,
    node_ids: &[NodeId],
    row: Option<&str>,
) -> Option<(String, Vec<NodeId>)> {
    let mut parts = Vec::new();
    let mut targets = Vec::new();
    for node_id in node_ids {
        let node = engine.structure.get(*node_id)?;
        let tex = match node.kind() {
            NodeKind::Scalar { name } => {
                let name = ident_to_tex(name);
                row.map_or(name.clone(), |row| format!("{name}_{{{row}}}"))
            }
            NodeKind::Array { name, length } => {
                let mut warnings = Vec::<TexWarning>::new();
                let name = ident_to_tex(name);
                let length = expression_to_tex(engine, length, &mut warnings);
                match row {
                    Some(row) => format!(
                        "{name}_{{{row},1}} \\; {name}_{{{row},2}} \\; \\cdots \\; {name}_{{{row},{length}_{{{row}}}}}"
                    ),
                    None => format!("{name}_1 \\; {name}_2 \\; \\cdots \\; {name}_{{{length}}}"),
                }
            }
            _ => continue,
        };
        parts.push(annotate(engine, *node_id, &tex));
        targets.push(*node_id);
    }
    (!parts.is_empty()).then(|| (parts.join(" \\qquad "), targets))
}

fn matrix_row(name: &str, row: &str, cols: &str) -> String {
    format!("{name}_{{{row},1}} \\; {name}_{{{row},2}} \\; \\cdots \\; {name}_{{{row},{cols}}}")
}

fn annotate(engine: &AstEngine, node_id: NodeId, tex: &str) -> String {
    let test_id = engine
        .structure
        .get(node_id)
        .and_then(|node| match node.kind() {
            NodeKind::Scalar { name }
            | NodeKind::Array { name, .. }
            | NodeKind::Matrix { name, .. } => Some(
                name.as_str()
                    .chars()
                    .filter(|character| character.is_ascii_alphanumeric() || *character == '_')
                    .collect::<String>(),
            ),
            _ => None,
        })
        .filter(|name| !name.is_empty());
    test_id.map_or_else(
        || format!("\\htmlData{{node-id={}}}{{{tex}}}", node_id.value()),
        |name| {
            format!(
                "\\htmlData{{node-id={},testid=format-token-{name}}}{{{tex}}}",
                node_id.value()
            )
        },
    )
}

fn push_line(
    lines: &mut Vec<InputFormatLineProjection>,
    depth: usize,
    tex: String,
    node_ids: Vec<NodeId>,
) {
    lines.push(InputFormatLineProjection {
        depth,
        tex,
        node_ids,
    });
}
