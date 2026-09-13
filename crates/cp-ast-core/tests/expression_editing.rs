use cp_ast_core::constraint::expression::{format_expression, try_parse_expression_str};
use cp_ast_core::operation::constraint_edit::{
    build_validated_constraint_actions, compose_constraint_expression,
};
use cp_ast_core::operation::draft_action::ConstraintDraft;
use cp_ast_core::operation::{Action, AstEngine, FillContent, LengthSpec, VarType};
use cp_ast_core::projection::full_projection::constraint_expression_candidates;
use cp_ast_core::projection::{ConstraintEditProjection, project_full};
use cp_ast_core::structure::NodeId;
use cp_ast_core::structure::Reference;

fn add(engine: &mut AstEngine, parent: NodeId, slot: &str, element: FillContent) -> NodeId {
    *engine
        .apply(&Action::AddSlotElement {
            parent,
            slot_name: slot.to_owned(),
            element,
        })
        .unwrap()
        .created_nodes
        .last()
        .unwrap()
}

fn scalar(engine: &mut AstEngine, name: &str, typ: VarType) -> NodeId {
    add(
        engine,
        engine.structure.root(),
        "children",
        FillContent::Scalar {
            name: name.to_owned(),
            typ,
        },
    )
}

fn range(target: NodeId, lower: &str, upper: &str) -> ConstraintDraft {
    ConstraintDraft {
        target_id: target,
        template: "Range".to_owned(),
        existing_constraint_id: None,
        lower: Some(lower.to_owned()),
        upper: Some(upper.to_owned()),
        over_var: None,
        charset: None,
    }
}

#[test]
fn expression_text_roundtrips_precedence_and_associativity() {
    for source in [
        "(N-1)*2",
        "N-(M-1)",
        "N/(M/2)",
        "(N^2)^3",
        "N^(2^3)",
        "min((N+1)*2,max(10^3,3))",
        "-N*2",
        "N*-2",
        "-2^2",
        "(-2)^2",
        "-9223372036854775808",
        "N+(M+1)",
    ] {
        let parsed = try_parse_expression_str(source).unwrap();
        let text = format_expression(&parsed, &|reference| match reference {
            Reference::Unresolved(name) => name.as_str().to_owned(),
            _ => panic!("unexpected resolved reference"),
        });
        assert_eq!(
            try_parse_expression_str(&text).unwrap(),
            parsed,
            "{source} => {text}"
        );
    }
    assert_eq!(
        try_parse_expression_str("(5-1)*2")
            .unwrap()
            .evaluate_constant(),
        Some(8)
    );
    assert_eq!(
        try_parse_expression_str("2^3^2")
            .unwrap()
            .evaluate_constant(),
        Some(512)
    );
    assert_eq!(
        try_parse_expression_str("-2^2")
            .unwrap()
            .evaluate_constant(),
        Some(-4)
    );
}

#[test]
fn malformed_expressions_are_rejected() {
    for source in [
        "",
        "N+",
        "(N+1",
        "N+1)",
        "N 2",
        "min(,1)",
        "2**3",
        "9223372036854775808",
    ] {
        assert!(try_parse_expression_str(source).is_err(), "{source}");
    }
}

#[test]
fn numeric_candidates_and_validation_share_the_same_eligibility() {
    let mut engine = AstEngine::new();
    let n = scalar(&mut engine, "N", VarType::Int);
    let m = scalar(&mut engine, "M", VarType::Int);
    scalar(&mut engine, "S", VarType::Str);
    scalar(&mut engine, "c", VarType::Char);
    let root = engine.structure.root();
    add(
        &mut engine,
        root,
        "children",
        FillContent::Array {
            name: "A".to_owned(),
            element_type: VarType::Int,
            length: LengthSpec::RefVar(n),
        },
    );
    let projection = project_full(&engine);
    assert_eq!(
        projection
            .constraints
            .sum_bound_targets
            .iter()
            .map(|v| v.name.as_str())
            .collect::<Vec<_>>(),
        ["N", "M"]
    );
    assert_eq!(
        constraint_expression_candidates(&engine, Some(m))
            .iter()
            .map(|v| v.name.as_str())
            .collect::<Vec<_>>(),
        ["N"]
    );
    for source in [
        "N+",
        "M",
        "S",
        "A",
        "missing",
        "N/0",
        "10^99",
        "min(N)",
        "unknown(N,2)",
        "2^-1",
        "0",
    ] {
        assert!(
            build_validated_constraint_actions(&engine, &range(m, "1", source)).is_err(),
            "{source}"
        );
    }
    assert!(
        build_validated_constraint_actions(&engine, &range(m, "1", "min(N*(N-1)/2,10^5)")).is_ok()
    );
}

#[test]
fn scope_and_dependency_cycles_are_excluded_from_expression_candidates() {
    let mut engine = AstEngine::new();
    let n = scalar(&mut engine, "N", VarType::Int);
    let m = scalar(&mut engine, "M", VarType::Int);
    for action in build_validated_constraint_actions(&engine, &range(m, "1", "N")).unwrap() {
        engine.apply(&action).unwrap();
    }
    assert!(
        !constraint_expression_candidates(&engine, Some(n))
            .iter()
            .any(|v| v.node_id == m)
    );
    assert!(build_validated_constraint_actions(&engine, &range(n, "1", "M")).is_err());
    let root = engine.structure.root();
    let repeat = add(
        &mut engine,
        root,
        "children",
        FillContent::Repeat {
            count: LengthSpec::RefVar(n),
        },
    );
    let k = add(
        &mut engine,
        repeat,
        "body",
        FillContent::Scalar {
            name: "K".to_owned(),
            typ: VarType::Int,
        },
    );
    assert!(
        !constraint_expression_candidates(&engine, Some(m))
            .iter()
            .any(|v| v.node_id == k)
    );
    assert!(
        constraint_expression_candidates(&engine, Some(k))
            .iter()
            .any(|v| v.node_id == n)
    );
}

#[test]
fn editing_a_sum_replaces_it_and_projects_its_formula() {
    let mut engine = AstEngine::new();
    let n = scalar(&mut engine, "N", VarType::Int);
    let mut draft = range(n, "1", "2*10^5");
    draft.template = "SumBound".to_owned();
    draft.over_var = Some("N".to_owned());
    let actions = build_validated_constraint_actions(&engine, &draft).unwrap();
    let applied = engine.apply(&actions[0]).unwrap();
    draft.existing_constraint_id = applied.created_constraints.first().copied();
    draft.upper = Some("10^5".to_owned());
    for action in build_validated_constraint_actions(&engine, &draft).unwrap() {
        engine.apply(&action).unwrap();
    }
    let projection = project_full(&engine);
    let sums = projection
        .constraints
        .items
        .iter()
        .filter(|item| matches!(item.edit, Some(ConstraintEditProjection::SumBound { .. })))
        .collect::<Vec<_>>();
    assert_eq!(sums.len(), 1);
    assert_eq!(sums[0].display, "ΣN ≤ 10^5");
    draft.upper = Some("N/0".to_owned());
    assert!(build_validated_constraint_actions(&engine, &draft).is_err());
    assert_eq!(
        project_full(&engine),
        projection,
        "a rejected draft must not mutate the document"
    );
}

#[test]
fn composition_applies_to_the_entire_expression() {
    assert_eq!(
        compose_constraint_expression("N-1", "multiply", "2").unwrap(),
        "(N-1)*2"
    );
    assert_eq!(
        compose_constraint_expression("N", "divide", "M/2").unwrap(),
        "N/(M/2)"
    );
    assert_eq!(
        compose_constraint_expression("N^2", "power", "3").unwrap(),
        "(N^2)^3"
    );
}

#[test]
fn tex_preserves_grouping_in_compound_bounds() {
    let engine = AstEngine::new();
    for (source, expected) in [
        ("(5-1)*2", "\\left(5 - 1\\right) \\times 2"),
        ("5-(3-1)", "5 - \\left(3 - 1\\right)"),
        ("(2^3)^2", "\\left(2^{3}\\right)^{2}"),
        ("1000^2", "\\left(10^{3}\\right)^{2}"),
        ("5/200000", "5 \\div \\left(2 \\times 10^{5}\\right)"),
        ("-9223372036854775808", "-9223372036854775808"),
    ] {
        let expression = try_parse_expression_str(source).unwrap();
        assert_eq!(
            cp_ast_core::render_tex::tex_helpers::expression_to_tex(
                &engine,
                &expression,
                &mut vec![]
            ),
            expected
        );
    }
}
