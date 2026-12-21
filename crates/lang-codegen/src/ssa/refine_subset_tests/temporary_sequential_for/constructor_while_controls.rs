use super::TERMINATING_CONSTRUCTOR_PREFIX;
use lang_frontend::{
    name_resolution::SourceUnitInput,
    parser::Expression,
    source::SourceMap,
    type_checking::{UnitExpressionId, standard_environments},
};

#[test]
fn constructor_while_real_exit_controls_keep_the_construction_plan() {
    for (name, replacement) in [
        ("false header", "while (false) { return }"),
        ("runtime header", "while (flag) { return }"),
        ("break to current loop", "while (true) { break }"),
        ("continue to current loop", "while (true) { continue }"),
        (
            "inner break leaves outer backedge",
            "while (true) { loop { break } }",
        ),
        (
            "return in a lambda is not a return from the enclosing callable",
            "while (true) { val callback: () -> Unit = { return }; callback(); break }",
        ),
        (
            "inner break does not mask outer break",
            "while (true) {\n    loop { break }\n    break\n}",
        ),
    ] {
        let text = TERMINATING_CONSTRUCTOR_PREFIX.replace("while (true) { return }", replacement);
        assert_ne!(text, TERMINATING_CONSTRUCTOR_PREFIX, "{name}");
        let mut sources = SourceMap::new();
        let text = format!("package p\n{text}");
        let (id, file) =
            crate::ssa::unit_lower_test_support::parsed(&mut sources, "p/main.ko", &text);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
        let (env, types) = standard_environments();
        let (names, typed, owned) =
            crate::ssa::unit_lower_test_support::analyze(&sources, &inputs, &env, &types);
        let [unit] = names.names().index().source_units() else {
            panic!("single source");
        };
        let (call, node) = file
            .ast()
            .expressions()
            .iter()
            .find(|(_, node)| {
                matches!(node.payload(), Expression::Call { .. })
                    && sources
                        .slice(node.span())
                        .is_ok_and(|text| text.starts_with("Plain(firstArgument(),"))
            })
            .expect("exact constructor call");
        let Expression::Call { arguments, .. } = node.payload() else {
            unreachable!();
        };
        let [_, conditional] = arguments.as_slice() else {
            panic!("two operands");
        };
        let call = UnitExpressionId::new(unit.id(), call);
        let conditional = UnitExpressionId::new(unit.id(), conditional.value);
        assert_eq!(
            typed.types().expression_falls_through(conditional),
            Some(true),
            "{name}"
        );
        assert_eq!(
            typed.types().expression_falls_through(call),
            Some(true),
            "{name}"
        );
        assert_eq!(
            typed.types().constructor_return_operand(call),
            None,
            "{name}"
        );
        let plans = owned
            .ownership()
            .construction_plans()
            .iter()
            .filter(|plan| plan.construction() == call)
            .collect::<Vec<_>>();
        let [plan] = plans.as_slice() else {
            panic!("{name}: expected one construction plan");
        };
        assert!(plan.terminating_operand().is_none(), "{name}");
        assert!(plan.root_obligation().is_some(), "{name}");
        assert_eq!(plan.deliveries().len(), 2, "{name}");
    }
}
