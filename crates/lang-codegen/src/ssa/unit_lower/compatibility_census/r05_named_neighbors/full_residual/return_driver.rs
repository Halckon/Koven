//! Final R05 original owning call result: source/physical custody is
//! authenticated separately from allocation provenance and the native stdout.
use super::*;
use crate::ssa::model::{
    ComparisonOperator, EntityId, LoanKind, Operation, ScalarConstant, TerminatorKind,
};

#[test]
#[ignore = "D10 R05 returned owner driver actual Refine"]
fn original_r05_returned_owner_driver_refines_actual_result_custody() {
    let case = &CASES[0];
    let source = full_original(case);
    for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
        let unit = analyze("app/main.ko", &source).unwrap();
        unit.assert_frontend_clean();
        let main = unit.declaration("main", SymbolKind::Function);
        let span = unit.declaration_span(main);
        assert_eq!((span.start(), span.end()), (214, 311));
        let target = unit.declaration("f", SymbolKind::Function);
        let target_span = unit.declaration_span(target);
        let (lowered, routes) = observe(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let [f] = module
            .functions
            .iter()
            .filter(|f| f.origin == Origin::Source(span))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact authored main")
        };
        let [callee] = module
            .functions
            .iter()
            .filter(|f| f.origin == Origin::Source(target_span))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact authored f")
        };
        assert_eq!(f.id, entry);
        for (row, scope) in [(f, span), (callee, target_span)] {
            let key = (row.name.clone(), scope.start(), scope.end());
            assert_eq!(
                routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                    .collect::<Vec<_>>(),
                ["refine"]
            );
        }
        assert_result_driver(&unit, f, callee.id);
    }
}

fn assert_result_driver(unit: &UnitSource, f: &Function, callee: crate::ssa::model::FunctionId) {
    let entry = f.block(f.entry_block().unwrap()).unwrap();
    assert!(entry.parameters.is_empty());
    let ops = |ids: &[crate::ssa::model::InstructionId]| {
        ids.iter()
            .map(|id| f.instruction(*id).unwrap())
            .collect::<Vec<_>>()
    };
    let header = ops(&entry.instructions);
    let [
        int,
        aggregate,
        allocation,
        call,
        root,
        begin,
        field,
        end,
        drop,
        literal,
        compare,
    ] = header.as_slice()
    else {
        panic!("exact constructed and returned owner, copied field then comparison")
    };
    assert_eq!(
        int.operation,
        Operation::Constant(ScalarConstant::Integer(7))
    );
    let [EntityId::Value(value)] = int.results.as_slice() else {
        panic!("actual constructor literal")
    };
    assert!(
        matches!(&aggregate.operation,Operation::AggregateConstruct{fields,..} if fields.as_slice()==[*value])
    );
    let [EntityId::Value(payload)] = aggregate.results.as_slice() else {
        panic!("actual aggregate")
    };
    assert!(
        matches!(allocation.operation,Operation::HeapAllocate{payload:actual,..} if actual==*payload)
    );
    assert_eq!(
        unit.sources().slice(allocation.origin.span()),
        Ok("Node(7)")
    );
    let [EntityId::Value(old)] = allocation.results.as_slice() else {
        panic!("original owner")
    };
    assert_eq!(
        call.operation,
        Operation::DirectCall {
            callee,
            receiver: None,
            arguments: vec![EntityId::Value(*old)]
        }
    );
    assert_eq!(unit.sources().slice(call.origin.span()), Ok("f(node)"));
    // New SSA result custody may represent the very same allocation. The old
    // argument is consumed by the call; only the actual returned Value drops.
    let [EntityId::Value(kept)] = call.results.as_slice() else {
        panic!("actual owned call result")
    };
    assert_ne!(old, kept);
    assert_eq!(root.operation, Operation::RootPlace { owner: *kept });
    let [EntityId::Place(place)] = root.results.as_slice() else {
        panic!("returned owner place")
    };
    assert_eq!(
        begin.operation,
        Operation::BorrowBegin {
            place: *place,
            kind: LoanKind::Shared
        }
    );
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        panic!("short field read loan")
    };
    assert_eq!(
        field.operation,
        Operation::HeapFieldRead {
            receiver: *loan,
            field: 0
        }
    );
    assert_eq!(unit.sources().slice(field.origin.span()), Ok("kept.n"));
    let [EntityId::Value(read)] = field.results.as_slice() else {
        panic!("copied field")
    };
    assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan });
    assert_eq!(drop.operation, Operation::Drop { owner: *kept });
    assert_eq!(unit.sources().slice(drop.origin.span()), Ok("kept"));
    assert_eq!(
        literal.operation,
        Operation::Constant(ScalarConstant::Integer(7))
    );
    let [EntityId::Value(expected)] = literal.results.as_slice() else {
        panic!("comparison literal")
    };
    assert_eq!(
        compare.operation,
        Operation::Compare {
            operator: ComparisonOperator::Equal,
            left: *read,
            right: *expected
        }
    );
    assert_eq!(
        unit.sources().slice(compare.origin.span()),
        Ok("kept.n == 7")
    );
    let term = entry.terminator.as_ref().unwrap();
    assert!(term.abort.is_none());
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        panic!("actual conditional")
    };
    assert_eq!(compare.results, [EntityId::Value(*condition)]);
    assert_ne!(when_true.target, when_false.target);
    let path = |edge: &crate::ssa::model::Edge| {
        assert!(edge.arguments.is_empty());
        let mut block = edge.target;
        let mut visited = std::collections::BTreeSet::new();
        let mut operations = Vec::new();
        loop {
            assert!(visited.insert(block));
            let actual = f.block(block).unwrap();
            assert!(actual.parameters.is_empty());
            operations.extend(ops(&actual.instructions));
            let term = actual.terminator.as_ref().unwrap();
            assert!(term.abort.is_none());
            match &term.kind {
                TerminatorKind::Branch(edge) => {
                    assert!(edge.arguments.is_empty());
                    block = edge.target;
                }
                TerminatorKind::Return { values } if values.is_empty() => return operations,
                _ => panic!("actual Unit branch exit"),
            }
        }
    };
    assert!(path(when_false).is_empty());
    let truth = path(when_true);
    let [literal, root, begin, print, end, drop] = truth.as_slice() else {
        panic!("true literal output only")
    };
    assert!(
        matches!(&literal.operation,Operation::StringLiteral{bytes,..} if bytes.as_slice()==b"kept")
    );
    let [EntityId::Value(output)] = literal.results.as_slice() else {
        panic!("literal owner")
    };
    assert_ne!(output, kept);
    assert_ne!(output, old);
    assert_eq!(root.operation, Operation::RootPlace { owner: *output });
    let [EntityId::Place(place)] = root.results.as_slice() else {
        panic!("literal place")
    };
    assert_eq!(
        begin.operation,
        Operation::BorrowBegin {
            place: *place,
            kind: LoanKind::Shared
        }
    );
    let [EntityId::Loan(output_loan)] = begin.results.as_slice() else {
        panic!("literal loan")
    };
    assert_ne!(output_loan, loan);
    assert_eq!(
        print.operation,
        Operation::PrintString {
            value: *output_loan
        }
    );
    assert_eq!(
        unit.sources().slice(print.origin.span()),
        Ok(r#"println("kept")"#)
    );
    assert_eq!(end.operation, Operation::BorrowEnd { loan: *output_loan });
    assert_eq!(drop.operation, Operation::Drop { owner: *output });
    assert_eq!(
        f.instructions.len(),
        17,
        "every physical instruction accounted for, no old owner drop"
    );
}
