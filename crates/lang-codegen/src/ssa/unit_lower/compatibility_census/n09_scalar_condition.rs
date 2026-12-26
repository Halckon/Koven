//! First actual ordinary Unit gate for the unchanged CLI N09 condition input.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::{LoweringErrorKind, refine::n09_scalar_probe};
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::UnitDropPoint,
    parser::{BinaryOperator, Expression},
    type_checking::{BuiltinType, ParameterMode, UnitCallReceiverOrigin, UnitExpressionId},
};

fn original_source() -> &'static str {
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/receiver_borrow_return_cli.rs"
    ))
    .split_once("fn generic_receiver_borrowed_scalar_condition_runs_in_both_entries() {")
    .unwrap()
    .1
    .split_once("const SOURCE: &str = r#\"")
    .unwrap()
    .1
    .split_once("\"#;")
    .unwrap()
    .0
}

#[test]
#[ignore = "first actual ordinary Unit rejection or verified route only; not native acceptance"]
fn original_n09_scalar_condition_observes_actual_unit_gate() {
    let source = original_source();
    for rooted in [false, true] {
        let (layout, unit) = if rooted {
            (
                "Rooted",
                UnitSource::analyze_rooted("n09-scalar-condition.ko", source).unwrap(),
            )
        } else {
            (
                "MemoryDocument",
                UnitSource::analyze("n09-scalar-condition.ko", source).unwrap(),
            )
        };
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(source)
        );
        let branch = unit.declaration("branch", SymbolKind::Function);
        let entry = unit.declaration("main", SymbolKind::Function);
        let span = unit.declaration_span(branch);
        let declaration = &unit.names().names().index().declarations()[branch.index()];
        assert_eq!(declaration.id(), branch);
        let source_unit = declaration.source_unit();
        let ast = unit.parsed().ast().expressions();
        let authored = |text| {
            let [id] = ast
                .iter()
                .filter_map(|(id, node)| {
                    let found = node.span();
                    (found.source_id() == span.source_id()
                        && span.start() <= found.start()
                        && found.end() <= span.end()
                        && unit.sources().slice(found) == Ok(text))
                    .then_some(id)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual N09 expression {text}")
            };
            UnitExpressionId::new(source_unit, id)
        };
        let getter = authored("holder.get()");
        let condition = authored("kept == 42");
        let kept = authored("kept");
        let holder = authored("holder");
        let Expression::Binary {
            left,
            operator: BinaryOperator::Equal,
            ..
        } = ast.get(condition.expression()).unwrap().payload()
        else {
            panic!("actual borrowed scalar comparison")
        };
        assert_eq!(*left, kept.expression());
        let types = unit.types();
        let int = types.types().builtin(BuiltinType::Int).unwrap();
        let boolean = types.types().builtin(BuiltinType::Boolean).unwrap();
        assert_eq!(types.expression_type(kept), Some(int));
        assert_eq!(types.expression_type(condition), Some(boolean));
        let call = types.call(getter).expect("real getter call descriptor");
        assert_eq!(call.expression(), getter);
        assert_eq!(call.return_type(), int);
        assert!(call.borrow_return().is_some());
        let receiver = call.receiver().unwrap();
        assert_eq!(
            receiver.origin(),
            UnitCallReceiverOrigin::Expression(holder)
        );
        assert_eq!(receiver.mode(), ParameterMode::Borrow);
        let reference = |expression: UnitExpressionId| {
            let span = ast.get(expression.expression()).unwrap().span();
            let [symbol] = unit
                .names()
                .names()
                .references_at(source_unit, span)
                .iter()
                .filter_map(|r| match r.target() {
                    UnitReferenceTarget::Symbol(symbol) => Some(*symbol),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one qualified operand symbol {expression:?}")
            };
            symbol
        };
        let owner = reference(holder);
        let binding = reference(kept);
        assert_ne!(owner, binding);
        let owned = unit.ownership();
        println!(
            "n09-gate {layout} source={span:?} unit={source_unit:?} getter={getter:?} call={call:?} owner={owner:?} kept={kept:?}/{binding:?} condition={condition:?}"
        );
        println!(
            "n09-gate {layout} actual-loans={:?} actual-binding-transports={:?} drops={:?}",
            owned.loans_ending_at(getter).collect::<Vec<_>>(),
            owned
                .borrow_binding_transports()
                .iter()
                .filter(|row| row.binding() == binding)
                .collect::<Vec<_>>(),
            owned
                .drops()
                .iter()
                .filter(|row| row.value_origin().source_id() == span.source_id()
                    && row.value_origin().start() >= span.start()
                    && row.value_origin().end() <= span.end())
                .collect::<Vec<_>>()
        );
        let ((lowered, completed), rows) =
            n09_scalar_probe::observe(span, source_unit, source, binding, getter, || {
                observe(|| unit.lower_entry(entry))
            });
        println!("n09-gate {layout} actual-visited={rows:?} completed={completed:?}");
        let [preflight] = rows.bindings.as_slice() else {
            panic!("one actual N09 binding frontier visit: {rows:?}");
        };
        assert_eq!(preflight.fact.binding(), binding);
        assert_eq!(preflight.fact.initializer(), getter);
        let [control] = ast
            .iter()
            .filter_map(|(id, node)| {
                matches!(node.payload(), Expression::If { condition: actual, .. } if *actual == condition.expression())
                    .then_some(id)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored If using the authenticated condition")
        };
        let expected = [condition.expression().index(), control.index()];
        assert_eq!(
            preflight.allowed.as_deref(),
            Some(expected.as_slice()),
            "only the authenticated comparison and its If may enter preflight"
        );

        println!(
            "n09-gate {layout} actual-binding={:?} ends={:?} allowed={:?} scope={:?}",
            preflight.fact, preflight.ends, preflight.allowed, preflight.scope
        );
        for &point in &preflight.ends {
            if let UnitDropPoint::AfterStatement(statement) = point {
                assert_eq!(statement.source_unit(), source_unit);
                let node = unit
                    .parsed()
                    .ast()
                    .statements()
                    .get(statement.statement())
                    .unwrap();
                println!(
                    "n09-gate {layout} authored-binding-end={point:?} span={:?} source={:?} syntax={:?}",
                    node.span(),
                    unit.sources().slice(node.span()),
                    node.payload()
                );
            }
        }

        assert!(
            rows.entry.len() <= 1 && rows.route.len() <= 1,
            "one actual branch planning"
        );
        if let [false] = rows.entry.as_slice() {
            assert!(rows.route.is_empty() && rows.subset.is_empty());
        }
        match lowered {
            Err(error) => {
                assert_eq!(
                    error.kind,
                    LoweringErrorKind::UnsupportedNode,
                    "{layout}: {error:?}"
                );
                let actual = error.span.expect("actual rejected source span");
                assert_eq!(actual.source_id(), span.source_id());
                println!(
                    "n09-gate {layout} actual-rejection={error:?} source={:?}",
                    unit.sources().slice(actual)
                );
            }
            Ok((program, actual_entry)) => {
                crate::ssa::verify::verify_program(&program).unwrap();
                crate::llvm::render_verified_program_with_entry(&program, actual_entry).unwrap();
                println!("n09-gate {layout} actual-final-verified entry={actual_entry:?}");
            }
        }
    }
}
