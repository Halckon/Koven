//! Diagnostic only: observe the exact mixed-linear native fixture without changing its route.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::model::{
    EntityId, EntityType, LoanKind, Operation, Origin, ScalarConstant, SsaTypeKind, TerminatorKind,
};
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::OwnershipBindingKind,
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitExpressionId},
};

#[test]
fn original_mixed_linear_borrow_string_reports_actual_route_and_signature() {
    let source = include_str!("../../refine_subset_tests/scalar/mixed_linear.ko");
    observe_mixed_linear(source, false);
}

#[test]
fn original_mixed_linear_conditional_control_reports_actual_route_and_signature() {
    // Consume the original native control's exact replacement rather than
    // supplying a neighboring conditional with a different caller or literal.
    let fixture = include_str!("../../refine_subset_tests/scalar/mixed_linear.ko");
    let control = include_str!("../../refine_subset_tests/scalar.rs")
        .split_once("fn refined_linear_and_legacy_branch_helpers_coexist_in_the_native_program()")
        .unwrap()
        .1
        .split_once("let conditional = source.replacen(")
        .unwrap()
        .1
        .split_once(");")
        .unwrap()
        .0;
    let [_, old, _, new, tail] = control.split('"').collect::<Vec<_>>()[..] else {
        panic!("exact native control replacement");
    };
    assert_eq!(old, "fun compat_tag(s: String): Int = 1");
    assert_eq!(new, "fun compat_tag(s: String): Int = if (true) 1 else 0");
    assert_eq!(tail.trim_end(), ",\n        1,");
    assert_eq!(fixture.matches(old).count(), 1);
    let source = fixture.replacen(old, new, 1);
    observe_mixed_linear(&source, true);
}

fn observe_mixed_linear(source: &str, conditional: bool) {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("mixed_linear.ko", source)
        } else {
            UnitSource::analyze("mixed_linear.ko", source)
        }
        .expect("original native fixture is a legal Unit");
        unit.assert_frontend_clean();
        let declaration = |name| unit.declaration(name, SymbolKind::Function);
        let tag = declaration("compat_tag");
        let span = unit.declaration_span(tag);
        let source_unit = unit.names().names().index().source_units()[0].id();
        let names = unit.names().names().source_units()[source_unit.index()].resolution();
        let [formal] = names
            .symbols()
            .iter()
            .filter(|symbol| {
                let marker = symbol.span();
                symbol.kind() == SymbolKind::ValueParameter
                    && symbol.name() == "s"
                    && marker.source_id() == span.source_id()
                    && marker.start() >= span.start()
                    && marker.end() <= span.end()
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual source-qualified parameter");
        };
        let formal = UnitSymbolId::new(source_unit, formal.id());
        let typed = unit.types();
        let owned = unit.ownership();
        assert_eq!(
            owned.binding_kind(formal),
            Some(OwnershipBindingKind::Shared)
        );
        let ast = unit.parsed().ast();
        if conditional {
            use lang_frontend::parser::{Expression, LiteralKind};
            let [(id, condition)] = ast
                .expressions()
                .iter()
                .filter_map(|(id, node)| match node.payload() {
                    Expression::If { condition, .. }
                        if node.span().source_id() == span.source_id()
                            && node.span().start() >= span.start()
                            && node.span().end() <= span.end() =>
                    {
                        Some((id, *condition))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact authored conditional in compat_tag");
            };
            let expression = ast.expressions().get(id).unwrap();
            let condition_node = ast.expressions().get(condition).unwrap();
            assert_eq!(
                unit.sources().slice(expression.span()),
                Ok("if (true) 1 else 0")
            );
            assert!(matches!(
                condition_node.payload(),
                Expression::Literal(LiteralKind::Boolean(true))
            ));
            let id = UnitExpressionId::new(source_unit, id);
            let condition = UnitExpressionId::new(source_unit, condition);
            assert_eq!(
                typed.expression_type(id),
                typed.types().builtin(BuiltinType::Int)
            );
            assert_eq!(
                typed.expression_type(condition),
                typed.types().builtin(BuiltinType::Boolean)
            );
            assert_eq!(typed.syntactic_if_outcomes(id), (true, false));
        }
        let [call] = ast
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                (unit.sources().slice(node.span()) == Ok("compat_tag(\"ok\")"))
                    .then_some(UnitExpressionId::new(source_unit, id))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one real main call");
        };
        let descriptor = typed.call(call).expect("resolved source call");
        assert_eq!(descriptor.target(), UnitCallTarget::Declaration(tag));
        let [argument] = descriptor.arguments() else {
            panic!("one typed formal mapping");
        };
        assert_eq!(argument.parameter_index(), 0);
        assert_eq!(argument.mode(), ParameterMode::Borrow);
        assert_eq!(
            Some(argument.parameter_type()),
            typed.types().builtin(BuiltinType::String)
        );
        assert_eq!(
            Some(descriptor.return_type()),
            typed.types().builtin(BuiltinType::Int)
        );
        assert_eq!(owned.call_may_dispatch(call), Some(true));
        assert!(owned.drops().iter().all(|row| {
            row.target() != lang_frontend::ownership_checking::UnitDropTarget::Named(formal)
        }));

        let (lowered, routes) = observe(|| unit.lower_entry(declaration("main")));
        let (program, entry) = lowered.expect("original ordinary Unit emits");
        crate::ssa::verify::verify_program(&program).expect("actual emitted Unit verifies");
        let module = program.module(entry.module()).unwrap();
        let [function] = module
            .functions
            .iter()
            .filter(|function| function.origin == Origin::Source(span))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored compat_tag body");
        };
        let main = module.function(entry).unwrap();
        assert_eq!(
            main.instructions.iter().filter(|instruction| matches!(
                instruction.operation, Operation::DirectCall { callee, .. } if callee == function.id()
            )).count(),
            1
        );
        let [incoming] = function.blocks[0].parameters.as_slice() else {
            panic!("one actual incoming operand");
        };
        let EntityType::Loan {
            kind: LoanKind::Shared,
            target,
        } = function.entity(*incoming).unwrap().ty
        else {
            panic!("actual Shared formal ABI");
        };
        assert_eq!(module.type_kind(target), Some(&SsaTypeKind::StringOwner));
        if conditional {
            // Retain the incoming Shared loan unchanged. This literal-only
            // body requires no reads, acquisitions or cleanup of its formal.
            assert!(
                function
                    .instructions
                    .iter()
                    .all(|row| matches!(row.operation, Operation::Constant(_)))
            );
            let [predicate] = function
                .instructions
                .iter()
                .filter(|row| {
                    matches!(
                        row.operation,
                        Operation::Constant(ScalarConstant::Boolean(true))
                    )
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual source Boolean predicate");
            };
            assert_eq!(unit.sources().slice(predicate.origin.span()), Ok("true"));
            let [EntityId::Value(value)] = predicate.results.as_slice() else {
                panic!("actual Boolean SSA value");
            };
            let TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } = &function
                .block(predicate.block)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind
            else {
                panic!("original conditional retains its structural edges");
            };
            assert_eq!(condition, value);
            assert_ne!(when_true.target, when_false.target);
            super::direct_unit_abi::assert_selected_literal_return(function, 1);
            crate::llvm::render_verified_program(&program)
                .expect("actual ordinary conditional LLVM verifies");
            println!(
                "mixed-linear conditional actual instructions={:?}",
                function.instructions
            );
        } else {
            let [constant] = function
                .instructions
                .iter()
                .filter(|instruction| {
                    matches!(
                        instruction.operation,
                        Operation::Constant(ScalarConstant::Integer(1))
                    )
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual constant return producer");
            };
            let [EntityId::Value(one)] = constant.results.as_slice() else {
                panic!("one actual SSA value produced");
            };
            let [returned] = function
                .blocks
                .iter()
                .filter_map(|block| match &block.terminator.as_ref()?.kind {
                    TerminatorKind::Return { values } => Some(values),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual ordinary return");
            };
            assert_eq!(returned.as_slice(), [*one]);
        }
        let key = (function.name.clone(), span.start(), span.end());
        let completed: Vec<_> = routes
            .iter()
            .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
            .collect();
        let [route] = completed.as_slice() else {
            panic!("one actual completed route for the original compat_tag: {completed:?}");
        };
        assert_eq!(
            *route, "refine",
            "both exact original native bodies must use ordinary Refine"
        );
        let label = if conditional {
            "mixed-linear-conditional"
        } else {
            "mixed-linear"
        };
        println!(
            "{label}\trooted={rooted}\t{route}\t{}\t{}\t{}\tshared-unused=true",
            function.name,
            span.start(),
            span.end()
        );
    }
}
