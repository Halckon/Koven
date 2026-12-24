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
            "the exact original Shared literal body must refine"
        );
        println!(
            "mixed-linear\trooted={rooted}\t{route}\t{}\t{}\t{}\tshared-unused=true",
            function.name,
            span.start(),
            span.end()
        );
    }
}
