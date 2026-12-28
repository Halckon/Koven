//! Diagnose the two exact remaining legal actors in R01's previously run
//! original Project. No new source, forced route, native replay or preset
//! Refine/Compatibility outcome for worker and main.
use super::super::{
    UnitSource,
    r05_named_neighbors::full_residual::{physical, source_facts},
};
use super::{key, observe, verify_program};
use crate::ssa::{
    model::{Operation, Origin},
    refine::route_gate_trace,
};
use lang_frontend::name_resolution::SymbolKind;

const CANONICAL: &str = include_str!("../canonical_std_graph.rs");

fn original_source() -> String {
    let marker = "fn canonical_text_forwarders_reborrow_exact_incoming_loans_and_refine() {";
    assert_eq!(CANONICAL.matches(marker).count(), 1);
    let raw = CANONICAL
        .split_once(marker)
        .unwrap()
        .1
        .split_once("let other = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(raw.len(), 166);
    let source = format!("package app\n{raw}");
    assert_eq!(source.len(), 178);
    // Raw and exact packaged hashes independently checked against main5fb,
    // the original 5ed7 Project and the current 7cff source.
    println!(
        "D10-R01 raw SHA=6af2a9fd4537b037bb78f50f407fdb2f21691aa12b9a6efe0a9cb382292ce074 packaged SHA=f33454c72f2cc241695c77a3f85b3d7c99e9d14108264d64e033d671caec414c source={source:?}"
    );
    source
}

#[test]
#[ignore = "D10-R01 whole original source residual gate trace, no native replay"]
fn original_r01_same_root_worker_main_report_actual_first_gate() {
    let source = original_source();
    for (layout, analyze) in [UnitSource::analyze_rooted, UnitSource::analyze]
        .into_iter()
        .enumerate()
    {
        let unit = analyze("app/main.ko", &source).expect("original legal packaged source");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(source.as_str())
        );
        let actors = [("worker", 12, 53), ("main", 108, 177)].map(|(name, start, end)| {
            let decl = unit.declaration(name, SymbolKind::Function);
            let span = unit.declaration_span(decl);
            assert_eq!(span.source_id(), unit.parsed().source_id());
            assert_eq!((span.start(), span.end()), (start, end));
            source_facts(&unit, decl, span);
            (name, decl, span)
        });
        let entry_decl = actors[1].1;
        let expected = actors.map(|(name, _, span)| (name, span.start(), span.end()));
        let forward_decl = unit.declaration("forward", SymbolKind::Function);
        let forward_span = unit.declaration_span(forward_decl);
        assert_eq!(forward_span.source_id(), unit.parsed().source_id());
        assert_eq!((forward_span.start(), forward_span.end()), (54, 107));
        route_gate_trace::observe(&expected, || {
            // One normal actual lower for the entire three-function program.
            let (lowered, routes) = observe(|| unit.lower_entry(entry_decl));
            let (program, entry) = lowered.expect("original whole program emitted");
            verify_program(&program).expect("actual valid SSA");
            crate::llvm::render_verified_program_with_entry(&program, entry)
                .expect("actual valid LLVM");
            let module = program.module(entry.module()).unwrap();
            let locate = |span| {
                let [f] = module
                    .functions
                    .iter()
                    .filter(|f| f.origin == Origin::Source(span))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one exact emitted ordinary source: {span:?}")
                };
                let identity = key(f);
                assert_eq!(
                    module
                        .functions
                        .iter()
                        .filter(|candidate| key(candidate) == identity)
                        .count(),
                    1
                );
                let [route] = routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&identity).then_some(route))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("unique actual route for {identity:?}")
                };
                assert!(matches!(
                    route,
                    "refine" | "compatibility" | "legacy-no-refine-entry"
                ));
                (f, route)
            };
            let (forward, forward_route) = locate(forward_span);
            assert_eq!(
                forward_route, "refine",
                "already migrated forward remains strict"
            );
            let (worker, _) = locate(actors[0].2);
            let (main, _) = locate(actors[1].2);
            assert_eq!(main.id, entry);
            // Preserve actual source-to-target edges, not just function
            // spellings or same output. Both are ordinary DirectCall ingress.
            for (caller, target, spelling) in [
                (forward, worker, "worker(a, a)"),
                (main, forward, r#"forward("a", "b")"#),
            ] {
                let [edge]=caller.instructions.iter().filter(|inst|matches!(inst.operation,Operation::DirectCall{callee,..} if callee==target.id)).collect::<Vec<_>>()[..] else {panic!("one exact actual ordinary ingress")};
                assert_eq!(unit.sources().slice(edge.origin.span()), Ok(spelling));
            }
            let actual = actors.map(|(name, _, span)| {
                let (f, route) = locate(span);
                println!(
                    "D10-R01 residual {name} rooted={} {span:?} actual-route={route}",
                    layout == 0
                );
                physical(&unit, f);
                (name, span, route)
            });
            route_gate_trace::verify(|name, start, end| {
                let [(_, span, route)] = actual
                    .iter()
                    .filter(|(n, s, _)| (*n, s.start(), s.end()) == (name, start, end))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual residual trace actor")
                };
                (*span, *route)
            });
        });
    }
}

#[test]
#[ignore = "D10-R01 exact migrated worker/main physical source proof"]
fn original_r01_worker_main_refine_actual_temporary_borrow_and_drop_order() {
    use crate::ssa::model::{
        EntityId, EntityType, LoanKind, ScalarConstant, SsaTypeKind, TerminatorKind,
    };
    let source = original_source();
    for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
        let unit = analyze("app/main.ko", &source).unwrap();
        unit.assert_frontend_clean();
        let entry_decl = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe(|| unit.lower_entry(entry_decl));
        let (program, entry) = lowered.unwrap();
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let module = program.module(entry.module()).unwrap();
        let locate = |name, start, end| {
            let span = unit.declaration_span(unit.declaration(name, SymbolKind::Function));
            assert_eq!(span.source_id(), unit.parsed().source_id());
            assert_eq!((span.start(), span.end()), (start, end));
            let [f] = module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique authored actor")
            };
            let identity = key(f);
            assert_eq!(
                routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&identity).then_some(route))
                    .collect::<Vec<_>>(),
                ["refine"]
            );
            f
        };
        let worker = locate("worker", 12, 53);
        let forward = locate("forward", 54, 107);
        let main = locate("main", 108, 177);
        assert_eq!(main.id, entry);
        super::assert_same_root_forwarding(module, forward, worker, &source);
        let [block] = worker.blocks.as_slice() else {
            panic!("worker straight line")
        };
        let [EntityId::Loan(a), EntityId::Loan(b)] = block.parameters.as_slice() else {
            panic!("two real incoming Shared Strings")
        };
        assert_ne!(a, b);
        for formal in &block.parameters {
            assert!(
                matches!(worker.entity(*formal).unwrap().ty,EntityType::Loan{kind:LoanKind::Shared,target} if module.type_kind(target)==Some(&SsaTypeKind::StringOwner))
            );
        }
        let [literal] = worker.instructions.as_slice() else {
            panic!("worker only literal, no incoming cleanup")
        };
        assert_eq!(
            literal.operation,
            Operation::Constant(ScalarConstant::Integer(1))
        );
        assert_eq!(unit.sources().slice(literal.origin.span()), Ok("1"));
        let [EntityId::Value(value)] = literal.results.as_slice() else {
            panic!("actual Int")
        };
        assert!(
            matches!(&block.terminator.as_ref().unwrap().kind,TerminatorKind::Return{values} if values.as_slice()==[*value])
        );
        assert_r01_main(&unit, main, forward.id);
    }
}

fn assert_r01_main(
    unit: &UnitSource,
    f: &crate::ssa::model::Function,
    callee: crate::ssa::model::FunctionId,
) {
    use crate::ssa::model::{
        ComparisonOperator, EntityId, LoanKind, ScalarConstant, TerminatorKind,
    };
    let entry = f.block(f.entry_block().unwrap()).unwrap();
    assert!(entry.parameters.is_empty());
    let ops = |ids: &[crate::ssa::model::InstructionId]| {
        ids.iter()
            .map(|id| f.instruction(*id).unwrap())
            .collect::<Vec<_>>()
    };
    let header = ops(&entry.instructions);
    let [a, ar, ab, b, br, bb, call, be, ae, bd, ad, literal, compare] = header.as_slice() else {
        panic!(
            "exact two source-ordered literals, loans, call, reverse Ends and Drops, then comparison"
        )
    };
    let assert_literal = |value: &crate::ssa::model::Instruction,
                          root: &crate::ssa::model::Instruction,
                          begin: &crate::ssa::model::Instruction,
                          bytes: &[u8],
                          spelling: &str| {
        assert!(
            matches!(&value.operation,Operation::StringLiteral{bytes:actual,..} if actual.as_slice()==bytes)
        );
        assert_eq!(unit.sources().slice(value.origin.span()), Ok(spelling));
        let [EntityId::Value(owner)] = value.results.as_slice() else {
            panic!("actual literal owner")
        };
        assert_eq!(root.operation, Operation::RootPlace { owner: *owner });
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
        let [EntityId::Loan(loan)] = begin.results.as_slice() else {
            panic!("literal loan")
        };
        (*owner, *loan)
    };
    let (ao, al) = assert_literal(a, ar, ab, b"a", r#""a""#);
    let (bo, bl) = assert_literal(b, br, bb, b"b", r#""b""#);
    assert_ne!(ao, bo);
    assert_ne!(al, bl);
    assert_eq!(
        call.operation,
        Operation::DirectCall {
            callee,
            receiver: None,
            arguments: vec![EntityId::Loan(al), EntityId::Loan(bl)]
        }
    );
    assert_eq!(
        unit.sources().slice(call.origin.span()),
        Ok(r#"forward("a", "b")"#)
    );
    let [EntityId::Value(result)] = call.results.as_slice() else {
        panic!("actual Int result")
    };
    assert_eq!(be.operation, Operation::BorrowEnd { loan: bl });
    assert_eq!(ae.operation, Operation::BorrowEnd { loan: al });
    assert_eq!(bd.operation, Operation::Drop { owner: bo });
    assert_eq!(ad.operation, Operation::Drop { owner: ao });
    assert_eq!(unit.sources().slice(bd.origin.span()), Ok(r#""b""#));
    assert_eq!(unit.sources().slice(ad.origin.span()), Ok(r#""a""#));
    assert_eq!(
        literal.operation,
        Operation::Constant(ScalarConstant::Integer(1))
    );
    let [EntityId::Value(one)] = literal.results.as_slice() else {
        panic!("comparison literal")
    };
    assert_eq!(
        compare.operation,
        Operation::Compare {
            operator: ComparisonOperator::Equal,
            left: *result,
            right: *one
        }
    );
    assert_eq!(
        unit.sources().slice(compare.origin.span()),
        Ok(r#"forward("a", "b") == 1"#)
    );
    let term = entry.terminator.as_ref().unwrap();
    assert!(term.abort.is_none());
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        panic!("real conditional")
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
                _ => panic!("ordinary Unit branch exit"),
            }
        }
    };
    assert!(path(when_false).is_empty());
    let truth = path(when_true);
    let [literal, root, begin, print, end, drop] = truth.as_slice() else {
        panic!("only true-arm independent literal")
    };
    let (owner, loan) = assert_literal(literal, root, begin, b"other", r#""other""#);
    assert_ne!(owner, ao);
    assert_ne!(owner, bo);
    assert_ne!(loan, al);
    assert_ne!(loan, bl);
    assert_eq!(print.operation, Operation::PrintString { value: loan });
    assert_eq!(
        unit.sources().slice(print.origin.span()),
        Ok(r#"println("other")"#)
    );
    assert_eq!(end.operation, Operation::BorrowEnd { loan });
    assert_eq!(drop.operation, Operation::Drop { owner });
    assert_eq!(
        f.instructions.len(),
        19,
        "all physical operations accounted for"
    );
}
