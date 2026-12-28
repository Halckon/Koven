//! Ordinary Unit nullable lowering and source-boundary contracts.
use lang_frontend::{
    name_resolution::{SourceUnitInput, SourceUnitKey, SymbolKind},
    source::SourceMap,
    type_checking::standard_environments,
};

use super::model::{EntityId, LoanKind, Operation, TerminatorKind};
use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;

#[path = "unit_lower_nullable_tests/x01.rs"]
mod x01;

#[test]
fn original_nullable_class_borrow_nested_if_reaches_verified_native() {
    x01::run_original();
}

#[test]
fn derived_nullable_class_null_path_skips_read_and_physical_release() {
    x01::run_null_control();
}

// Ten unchanged lowering.ko sources retain the historical compiler-success oracle
// through sixteen independent Unit roots, including unreachable helpers.
// This does not assert whole-file/native or exact CFG equivalence.
fn verify_original_assertion_roots(case: &str, text: &str, roots: &[&str], callees: &[&str]) {
    let source = UnitSource::analyze("lowering.ko", text)
        .unwrap_or_else(|error| panic!("original assertion source admission: {error:?}\n{text}"));
    source.assert_frontend_clean();
    assert!(source.ownership().deferred().is_empty());
    let [document] = source.names().names().index().source_units() else {
        panic!("one original MemoryDocument for {case}");
    };
    assert_eq!(document.key(), &SourceUnitKey::MemoryDocument);
    assert_eq!(document.source_id(), source.parsed().source_id());
    assert_eq!(
        source.sources().source_name(document.source_id()),
        Ok("lowering.ko")
    );
    assert_eq!(source.sources().source_text(document.source_id()), Ok(text));
    for &root in roots {
        let declaration = source.declaration(root, SymbolKind::Function);
        let span = source.declaration_span(declaration);
        let (program, entry) = source.lower_entry(declaration).unwrap_or_else(|error| {
            panic!("original assertion root {root} lowering: {error:?}\n{text}")
        });
        let module = program.module(entry.module()).expect("entry's own Program");
        let function = module.function(entry).expect("real root function");
        assert_eq!(function.origin.span(), span, "original root {root}");
        if root == "inspect" {
            for &callee in callees {
                let declaration = source.declaration(callee, SymbolKind::Function);
                let span = source.declaration_span(declaration);
                let emitted = program
                    .modules
                    .iter()
                    .flat_map(|module| &module.functions)
                    .filter(|function| function.origin.span() == span)
                    .collect::<Vec<_>>();
                let [target] = emitted.as_slice() else {
                    panic!("original callee {callee} must be emitted exactly once: {text}");
                };
                let calls = function.instructions.iter().filter(|instruction| matches!(
                    instruction.operation,
                    Operation::DirectCall { callee: id, receiver: None, .. } if id == target.id
                )).collect::<Vec<_>>();
                let [call] = calls.as_slice() else {
                    panic!("{case}: inspect calls original {callee} exactly once");
                };
                assert_eq!(call.origin.span().source_id(), document.source_id());
                assert!(
                    source
                        .sources()
                        .slice(call.origin.span())
                        .unwrap()
                        .starts_with(&format!("{callee}("))
                );
                assert_eq!(
                    source
                        .sources()
                        .slice(target.origin.span())
                        .unwrap()
                        .split('(')
                        .next(),
                    Some(format!("fun {callee}").as_str())
                );
            }
        }
        if root == "inspect" || case == "drop-extracted" {
            assert_original_assertion_semantics(case, text, function);
        }
        super::verify::verify_program(&program).unwrap_or_else(|error| {
            panic!("original assertion root {root} SSA verification: {error:?}\n{text}")
        });
        // Parameterized roots remain real functions; no fabricated no-argument native entry.
        crate::llvm::render_verified_program(&program).unwrap_or_else(|error| {
            panic!("original assertion root {root} complete LLVM: {error:?}\n{text}")
        });
    }
}

#[test]
fn non_null_assertion_drops_the_extracted_parameter_owner() {
    let original = "class Resource {}\nfun run(own source: Resource?) { val extracted = source!! }";
    verify_original_assertion_roots("drop-extracted", original, &["run"], &[]);
}

#[test]
fn non_null_assertion_preserves_pending_value_arguments_across_its_branch() {
    // The first owner has been evaluated, but only the eventual call consumes it.
    let analysis = String::from(
        "class Node()\nfun take(own first: Node, own second: Node): Node = first\nfun inspect(own first: Node, own second: Node?): Node = take(first, second!!)",
    );
    verify_original_assertion_roots("pending", &analysis, &["inspect"], &["take"]);
}

#[test]
fn non_null_assertion_temporary_group_and_borrowed_call_results_keep_one_owner() {
    for (case, body) in [
        ("temporary", "fun inspect(): Node = make()!!"),
        ("grouped", "fun inspect(own node: Node?): Node = ((node))!!"),
        (
            "borrowed",
            "fun inspect(own node: Node?): Unit = observe(Node(), node!!)",
        ),
        (
            "boolean",
            "fun inspect(own node: Node?, flag: Boolean): Node = (if (flag) { node } else { make() })!!",
        ),
        (
            "nullable",
            "fun inspect(own probe: Node?, own node: Node?): Node = (if (probe == null) { node } else { make() })!!",
        ),
    ] {
        let analysis = format!(
            "class Node()\nfun make(): Node? {{ val result: Node? = Node()\nreturn result }}\nfun observe(first: Node, second: Node): Unit {{}}\n{body}"
        );
        // The old whole-file planner also emitted helpers not called by inspect.
        let (roots, callees): (&[&str], &[&str]) = match case {
            "temporary" | "boolean" | "nullable" => (&["inspect", "observe"], &["make"]),
            "grouped" => (&["inspect", "make", "observe"], &[]),
            "borrowed" => (&["inspect", "make"], &["observe"]),
            _ => unreachable!("five original bodies"),
        };
        verify_original_assertion_roots(case, &analysis, roots, callees);
    }
}

#[test]
fn non_null_assertion_later_transfer_cleans_pending_value_owner() {
    for (case, body) in [
        (
            "return",
            "fun inspect(own first: Node, own second: Node?, flag: Boolean): Node = take(first, (if (flag) { return Node() } else { second })!!)",
        ),
        (
            "break",
            "fun inspect(own first: Node, own second: Node?, flag: Boolean): Node { loop { val result = take(first, (if (flag) { break } else { second })!!)\nbreak }\nreturn Node() }",
        ),
        (
            "continue",
            "fun inspect(flag: Boolean): Node { loop { val first = Node()\nval second: Node? = Node()\nval result = take(first, (if (flag) { continue } else { second })!!)\nbreak }\nreturn Node() }",
        ),
        (
            "nested-break",
            "fun inspect(own first: Node, own second: Node?, flag: Boolean): Node = take(first, (if (flag) { loop { break }\nsecond } else { second })!!)",
        ),
    ] {
        let analysis = format!(
            "class Node()\nfun take(own first: Node, own second: Node): Node = first\n{body}"
        );
        verify_original_assertion_roots(case, &analysis, &["inspect"], &["take"]);
    }
}

// Follow real CFG argument columns, never assume arena IDs or block numbering.
fn transported_entities(
    function: &super::model::Function,
    seed: EntityId,
) -> std::collections::BTreeSet<EntityId> {
    use super::model::Edge;
    let mut entities = std::collections::BTreeSet::from([seed]);
    loop {
        let previous = entities.len();
        for block in &function.blocks {
            let edges: Vec<&Edge> = match &block.terminator.as_ref().unwrap().kind {
                TerminatorKind::Branch(edge) => vec![edge],
                TerminatorKind::Conditional {
                    when_true,
                    when_false,
                    ..
                } => vec![when_true, when_false],
                TerminatorKind::NullableBranch {
                    when_null,
                    when_non_null,
                    ..
                } => vec![when_null, when_non_null],
                _ => vec![],
            };
            for edge in edges {
                for (argument, parameter) in edge
                    .arguments
                    .iter()
                    .zip(&function.block(edge.target).unwrap().parameters)
                {
                    if entities.contains(argument) {
                        entities.insert(*parameter);
                    }
                }
            }
        }
        if entities.len() == previous {
            return entities;
        }
    }
}

fn assert_original_assertion_semantics(case: &str, text: &str, function: &super::model::Function) {
    use super::model::{AbortReason, Origin};
    let branches = function
        .blocks
        .iter()
        .filter_map(|block| {
            let terminator = block.terminator.as_ref().unwrap();
            let span = terminator.origin.span();
            if text[span.start()..span.end()].ends_with("!!")
                && let TerminatorKind::NullableBranch {
                    owner,
                    when_null,
                    when_non_null,
                    view,
                } = &terminator.kind
            {
                return Some((span, *owner, when_null, when_non_null, *view));
            }
            None
        })
        .collect::<Vec<_>>();
    let [(span, owner, null, success, proof)] = branches.as_slice() else {
        panic!("{case}: exactly one source-qualified assertion branch");
    };
    assert_eq!(span.source_id(), function.origin.span().source_id());
    if matches!(case, "temporary" | "boolean" | "nullable") {
        let calls = function
            .instructions
            .iter()
            .filter(|item| matches!(item.operation, Operation::DirectCall { .. }))
            .collect::<Vec<_>>();
        let [make] = calls.as_slice() else {
            panic!("original make() evaluates once");
        };
        assert!(transported_entities(function, make.results[0]).contains(&EntityId::Value(*owner)));
    }
    if matches!(case, "grouped" | "boolean" | "nullable" | "drop-extracted") {
        let column = usize::from(case == "nullable");
        assert!(
            transported_entities(function, function.blocks[0].parameters[column])
                .contains(&EntityId::Value(*owner)),
            "original node reaches assertion, not an unrelated owner"
        );
    }
    let failure = function.block(null.target).unwrap();
    assert!(
        failure.instructions.is_empty(),
        "abort does not unwind owners"
    );
    let abort = failure.terminator.as_ref().unwrap();
    assert_eq!(abort.kind, TerminatorKind::Abort);
    assert_eq!(abort.origin, Origin::Source(*span));
    assert_eq!(
        abort.abort,
        Some(AbortReason::Text("null assertion failed".into()))
    );
    let success_block = function.block(success.target).unwrap();
    assert_eq!(
        success_block.parameters.last(),
        Some(&EntityId::Loan(*proof))
    );
    let owner_columns = success
        .arguments
        .iter()
        .enumerate()
        .filter(|(_, value)| **value == EntityId::Value(*owner))
        .collect::<Vec<_>>();
    let [(column, _)] = owner_columns.as_slice() else {
        panic!("{case}: nullable owner is carried exactly once");
    };
    assert_eq!(null.arguments, success.arguments);
    let EntityId::Value(rebound) = success_block.parameters[*column] else {
        panic!("rebound nullable owner");
    };
    let takes = function
        .instructions
        .iter()
        .filter(|instruction| matches!(instruction.operation, Operation::NullableTake { .. }))
        .collect::<Vec<_>>();
    let [take] = takes.as_slice() else {
        panic!("{case}: one consuming extraction");
    };
    assert_eq!(take.block, success.target);
    assert_eq!(take.origin, Origin::Source(*span));
    assert_eq!(
        take.operation,
        Operation::NullableTake {
            owner: rebound,
            proof: *proof
        }
    );
    let [result @ EntityId::Value(_)] = take.results.as_slice() else {
        panic!("one asserted owner");
    };
    let operations = success_block
        .instructions
        .iter()
        .map(|id| function.instruction(*id).unwrap())
        .collect::<Vec<_>>();
    let take_at = operations
        .iter()
        .position(|item| item.id == take.id)
        .unwrap();
    assert!(
        !operations[..take_at]
            .iter()
            .any(|item| matches!(item.operation, Operation::Drop { owner } if owner == rebound))
    );

    if matches!(
        case,
        "pending" | "return" | "break" | "continue" | "nested-break"
    ) {
        let first = if case == "continue" {
            let start = text.find("val first = Node()").unwrap() + "val first = ".len();
            let allocations = function
                .instructions
                .iter()
                .filter(|item| {
                    item.origin.span().start() == start
                        && matches!(item.operation, Operation::HeapAllocate { .. })
                })
                .collect::<Vec<_>>();
            let [allocation] = allocations.as_slice() else {
                panic!("original pending Node() evaluated once");
            };
            allocation.results[0]
        } else {
            function.blocks[0].parameters[0]
        };
        assert!(matches!(first, EntityId::Value(_)));
        let carried = transported_entities(function, first);
        let pending_columns = success
            .arguments
            .iter()
            .enumerate()
            .filter(|(_, entity)| carried.contains(entity))
            .collect::<Vec<_>>();
        let [(pending_column, _)] = pending_columns.as_slice() else {
            panic!("{case}: one pending owner column");
        };
        assert_ne!(pending_column, column);
        let calls = operations
            .iter()
            .enumerate()
            .filter(|(_, item)| matches!(item.operation, Operation::DirectCall { .. }))
            .collect::<Vec<_>>();
        let [(call_at, call)] = calls.as_slice() else {
            panic!("one take call after extraction");
        };
        assert!(*call_at > take_at);
        let Operation::DirectCall {
            receiver,
            arguments,
            ..
        } = &call.operation
        else {
            unreachable!()
        };
        assert_eq!(*receiver, None);
        assert_eq!(
            arguments,
            &[success_block.parameters[*pending_column], *result]
        );
        assert_ne!(
            arguments[0], first,
            "pending value must use successor identity"
        );
        let drops = function.instructions.iter().filter(|item| matches!(item.operation, Operation::Drop { owner } if carried.contains(&EntityId::Value(owner)))).collect::<Vec<_>>();
        assert_eq!(
            drops.len(),
            usize::from(matches!(case, "return" | "break" | "continue")),
            "{case}: expected abandoned-owner count for this original source"
        );
        // This is a source-case count/identity oracle, not a separate proof of
        // which return/break/continue edge executed. The verifier remains required.
        for drop in drops {
            assert_ne!(
                drop.block, success.target,
                "successful delivery never drops pending owner"
            );
            let block = function.block(drop.block).unwrap();
            assert!(!block.instructions.iter().any(|id| matches!(
                function.instruction(*id).unwrap().operation,
                Operation::DirectCall { .. }
            )));
        }
    } else if case == "borrowed" {
        let calls = operations
            .iter()
            .enumerate()
            .filter(|(_, item)| matches!(item.operation, Operation::DirectCall { .. }))
            .collect::<Vec<_>>();
        let [(call_at, call)] = calls.as_slice() else {
            panic!("one observe call");
        };
        assert!(*call_at > take_at);
        let Operation::DirectCall {
            arguments,
            receiver: None,
            ..
        } = &call.operation
        else {
            panic!("ordinary observe call");
        };
        let [EntityId::Loan(first), EntityId::Loan(second)] = arguments.as_slice() else {
            panic!("both observe arguments are borrowed");
        };
        assert_ne!(first, second);
        let allocations = function
            .instructions
            .iter()
            .filter(|item| matches!(item.operation, Operation::HeapAllocate { .. }))
            .collect::<Vec<_>>();
        let [allocation] = allocations.as_slice() else {
            panic!("one pending Node() temporary");
        };
        assert_eq!(
            &text[allocation.origin.span().start()..allocation.origin.span().end()],
            "Node()"
        );
        let EntityId::Value(temporary) = allocation.results[0] else {
            panic!("temporary owner");
        };
        let places = function
            .instructions
            .iter()
            .filter(|item| item.operation == Operation::RootPlace { owner: temporary })
            .collect::<Vec<_>>();
        let [place] = places.as_slice() else {
            panic!("temporary root place");
        };
        let EntityId::Place(place) = place.results[0] else {
            unreachable!()
        };
        let loans = function
            .instructions
            .iter()
            .filter(|item| {
                item.operation
                    == Operation::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    }
            })
            .collect::<Vec<_>>();
        let [loan] = loans.as_slice() else {
            panic!("pending temporary borrow begins once");
        };
        let loans = transported_entities(function, loan.results[0]);
        assert!(
            loans.contains(&EntityId::Loan(*first)),
            "observe borrows the pending temporary, not the extracted second owner"
        );
        for (seed, loan) in [(EntityId::Value(temporary), first), (*result, second)] {
            let owners = transported_entities(function, seed);
            let drops = operations.iter().enumerate().filter(|(_, item)| matches!(item.operation, Operation::Drop { owner } if owners.contains(&EntityId::Value(owner)))).collect::<Vec<_>>();
            let [(drop_at, _)] = drops.as_slice() else {
                panic!("each borrowed temporary owner drops once after the call");
            };
            let ends = operations
                .iter()
                .enumerate()
                .filter(|(_, item)| item.operation == Operation::BorrowEnd { loan: *loan })
                .collect::<Vec<_>>();
            let [(end_at, _)] = ends.as_slice() else {
                panic!("each exact call loan ends once");
            };
            assert!(
                *call_at < *end_at && *end_at < *drop_at,
                "call, exact loan end, then its owner drop"
            );
        }
        let borrow = operations
            .iter()
            .find(|item| item.results == [EntityId::Loan(*second)])
            .unwrap();
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = borrow.operation
        else {
            panic!("borrow extracted owner");
        };
        assert!(operations.iter().any(|item| item.results == [EntityId::Place(place)] && matches!(item.operation, Operation::RootPlace { owner } if EntityId::Value(owner) == *result)));
    } else if case == "drop-extracted" {
        let EntityId::Value(result) = result else {
            unreachable!()
        };
        let drops = function
            .instructions
            .iter()
            .filter(|item| matches!(item.operation, Operation::Drop { .. }))
            .collect::<Vec<_>>();
        let [drop] = drops.as_slice() else {
            panic!("the source owner must be released exactly once");
        };
        assert_eq!(drop.operation, Operation::Drop { owner: *result });
        assert!(
            operations[take_at + 1..]
                .iter()
                .any(|item| item.id == drop.id)
        );
        assert!(matches!(
            success_block.terminator.as_ref().unwrap().kind,
            TerminatorKind::Return { ref values } if values.is_empty()
        ));
    } else {
        assert!(matches!(
            case,
            "temporary" | "grouped" | "boolean" | "nullable"
        ));
        let TerminatorKind::Return { values } = &success_block.terminator.as_ref().unwrap().kind
        else {
            panic!("asserted owner returns from success");
        };
        let EntityId::Value(result) = result else {
            unreachable!()
        };
        assert_eq!(values, &[*result]);
        assert!(
            !operations.iter().any(
                |item| matches!(item.operation, Operation::Drop { owner } if owner == *result)
            )
        );
    }
}

#[test]
fn original_nullable_node_tail_move_stops_at_unsupported_result() {
    let original = include_str!(
        "../../../lang-frontend/tests/ownership_nullable_when/fixtures/move-node-root.ko"
    );
    with_original_nullable_inputs(original, "nullable-node-move.ko", "extract(item)", |unit| {
        let entry = unit.declaration("entry", SymbolKind::Function);
        let error = unit
            .lower_entry(entry)
            .err()
            .expect("moving the payload is unsupported");
        assert_eq!(error.kind, super::LoweringErrorKind::UnsupportedNode);
        let span = error.span.expect("the exact original expression");
        assert_eq!(span.source_id(), unit.parsed().source_id());
        assert_eq!(span.start(), original.find("when").unwrap());
        assert_eq!(span.end(), original.len());
        assert_eq!(
            unit.sources().slice(span),
            Ok("when (x) { null -> Node(); else -> x }")
        );
    });
}

#[test]
fn original_nullable_named_borrow_calls_read_only_on_the_present_edge() {
    let original = include_str!(
        "../../../lang-frontend/tests/ownership_nullable_when/fixtures/named-borrow-read.ko"
    );
    with_original_nullable_inputs(original, "named-borrow-read.ko", "test(item)", |unit| {
        let entry = unit.declaration("entry", SymbolKind::Function);
        let (program, entry) = unit.lower_entry(entry).expect("shared nullable subject");
        crate::llvm::render_verified_program(&program).unwrap();
        let span = unit.declaration_span(unit.declaration("test", SymbolKind::Function));
        let module = program.module(entry.module()).unwrap();
        let test = module
            .functions
            .iter()
            .find(|f| f.origin.span() == span)
            .unwrap();
        let (present, view) = super::lower_frontend_tests::assert_borrowed_class_when(test);
        let mut calls = test
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::DirectCall { .. }));
        let call = calls.next().expect("read(x) is reachable");
        assert!(calls.next().is_none());
        assert_eq!(unit.sources().slice(call.origin.span()), Ok("read(x)"));
        assert_eq!(call.block, present);
        assert!(
            matches!(&call.operation, Operation::DirectCall { arguments, .. }
            if arguments == &[EntityId::Loan(view)])
        );
    });
}

fn with_original_nullable_inputs(
    original: &str,
    path: &str,
    invocation: &str,
    check: impl Fn(&UnitSource),
) {
    // Keep the accepted original declaration untouched. The wrapper only makes it reachable.
    for rooted in [false, true] {
        for initializer in ["null", "Node()"] {
            let text = format!(
                "{original}\nfun entry(): Unit {{ val item: Node? = {initializer}; val result = {invocation} }}"
            );
            let unit = if rooted {
                UnitSource::analyze_rooted(path, &text)
            } else {
                UnitSource::analyze(path, &text)
            }
            .expect("original source admission");
            unit.assert_frontend_clean();
            let source = unit.parsed().source_id();
            assert_eq!(unit.sources().source_text(source), Ok(text.as_str()));
            let [document] = unit.names().names().index().source_units() else {
                panic!("one original source");
            };
            assert_eq!(document.source_id(), source);
            assert_eq!(
                matches!(document.key(), SourceUnitKey::MemoryDocument),
                !rooted
            );
            check(&unit);
        }
    }
}

#[path = "unit_lower_nullable_tests/partial_owned_call.rs"]
mod partial_owned_call;

#[test]
fn nullable_field_subject_lowers_without_narrowing_the_field() {
    // SPEC-1393：分支仍按 `Node?` 借用 `h.item`，不产生非空视图。
    let source = UnitSource::analyze(
        "unstable-field.ko",
        include_str!(
            "../../../lang-frontend/tests/ownership_nullable_when/fixtures/unstable-field.ko"
        ),
    )
    .expect("typed source");
    source.assert_frontend_clean();
    let entry = source.declaration("test", SymbolKind::Function);
    source
        .lower_entry(entry)
        .expect("a field subject only reads its presence");
}

#[test]
fn original_nullable_index_projection_stops_at_unsupported_subject() {
    let text = include_str!(
        "../../../lang-frontend/tests/ownership_nullable_when/fixtures/unstable-index.ko"
    );
    assert_projected_when_boundary(text, "unstable-index.ko", "test(listOf<Node?>(null))");
}

fn assert_projected_when_boundary(original: &str, path: &str, invoke: &str) {
    use super::{
        LoweringErrorKind,
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, parsed},
    };
    use lang_frontend::{
        name_resolution::SourceUnitKey, type_checking::complete_compilation_unit_types,
    };

    let text = format!("{original}\nfun entry(): Unit {{ {invoke} }}");
    let mut sources = SourceMap::new();
    let (source, file) = parsed(&mut sources, path, &text);
    assert_eq!(
        sources.source_text(source).unwrap().get(..original.len()),
        Some(original)
    );
    let (name_environment, environment) = standard_environments();
    for rooted in [false, true] {
        let inputs = [if rooted {
            SourceUnitInput::new("root", path, source, &file)
        } else {
            SourceUnitInput::memory_document(source, &file)
        }];
        let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &environment);
        complete_compilation_unit_types(&sources, &inputs, &names, &environment, typed.types())
            .unwrap();
        let index = names.names().index();
        let [unit] = index.source_units() else {
            panic!("one real source")
        };
        assert_eq!(unit.source_id(), source);
        assert_eq!(matches!(unit.key(), SourceUnitKey::MemoryDocument), !rooted);
        let entry = index
            .declarations()
            .iter()
            .find(|d| d.name() == "entry")
            .unwrap()
            .id();
        let error = lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &environment,
            &typed,
            &owned,
            entry,
        )
        .err()
        .unwrap_or_else(|| panic!("requires an actual Unit witness for {path}, rooted={rooted}"));
        assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode);
        let span = error.span.unwrap();
        let start = original.find("when (").unwrap();
        assert_eq!(span.source_id(), source);
        assert_eq!(sources.slice(span), Ok(&original[start..]));
    }
}

#[test]
fn copyable_get_or_null_elvis_extracts_only_when_present_and_calls_fallback_only_when_absent() {
    assert_copyable_elvis_edges(
        r#"
fun fallback(): Double = 4.5
fun read(values: List<Double>, index: Int): Double = values.getOrNull(index) ?: fallback()
"#,
    );
}

#[test]
fn copyable_integer_elvis_calls_the_scalar_fallback_only_on_the_absent_edge() {
    for op in ["xs.getOrNull(n)", "n.checkedPlus(1)", "wide.toIntOrNull()"] {
        assert_copyable_elvis_edges(&format!(
            "fun fallback(n: Int): Int = n\n\
             fun read(xs: List<Int>, n: Int, wide: Long): Int = {op} ?: fallback(n)"
        ));
    }
}

pub(super) fn assert_copyable_elvis_edges(text: &str) {
    let source = UnitSource::analyze("lookup.ko", text).expect("typed source");
    source.assert_frontend_clean();
    let read = source.declaration("read", SymbolKind::Function);
    let fallback = source.declaration("fallback", SymbolKind::Function);
    let (program, entry) = source.lower_entry(read).expect("verified nullable lookup");
    let module = program.module(entry.module()).unwrap();
    let function = module.function(entry).unwrap();
    let fallback = module
        .functions
        .iter()
        .find(|function| function.origin.span() == source.declaration_span(fallback))
        .unwrap();
    let mut branches = function.blocks.iter().filter_map(|block| {
        let TerminatorKind::NullableBranch {
            when_null,
            when_non_null,
            ..
        } = &block.terminator.as_ref()?.kind
        else {
            return None;
        };
        Some((when_null, when_non_null))
    });
    let (absent, present) = branches.next().expect("Elvis presence decision");
    assert!(branches.next().is_none());
    let calls = function
        .instructions
        .iter()
        .filter(|instruction| {
            matches!(instruction.operation, Operation::DirectCall { callee, .. } if callee == fallback.id)
        })
        .collect::<Vec<_>>();
    let [call] = calls.as_slice() else {
        panic!("one fallback call");
    };
    assert_eq!(call.block, absent.target);
    let takes = function
        .instructions
        .iter()
        .filter(|instruction| matches!(instruction.operation, Operation::NullableTake { .. }))
        .collect::<Vec<_>>();
    let [take] = takes.as_slice() else {
        panic!("one nullable payload extraction");
    };
    assert_eq!(take.block, present.target);

    super::verify::verify_program(&program).expect("lookup SSA validates");
    crate::llvm::render_verified_program(&program).expect("lookup LLVM validates");
}

#[test]
fn projected_get_or_null_borrows_the_field_and_reads_only_the_in_bounds_edge() {
    let source = UnitSource::analyze(
        "field_lookup.ko",
        r#"
class Batch(val entries: Array<Int>)
fun read(own batch: Batch, index: Int): Int? = batch.entries.getOrNull(index)
"#,
    )
    .expect("typed field lookup");
    source.assert_frontend_clean();
    let declaration = source.declaration("read", SymbolKind::Function);
    let (program, entry) = source
        .lower_entry(declaration)
        .expect("verified field lookup");
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let instructions = &function.instructions;

    let (element, container) = instructions
        .iter()
        .find_map(|instruction| match instruction.operation {
            Operation::ContainerElementPlace {
                owner: EntityId::Loan(loan),
                ..
            } => Some((instruction, EntityId::Loan(loan))),
            _ => None,
        })
        .expect("one element place from the shared container loan");
    let (loan, field_place) = instructions
        .iter()
        .find_map(|instruction| match instruction.operation {
            Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } => instruction
                .results
                .first()
                .map(|loan| (*loan, EntityId::Place(place))),
            _ => None,
        })
        .expect("one field borrow");
    assert!(instructions.iter().any(|instruction| {
        instruction.results.contains(&field_place)
            && matches!(instruction.operation, Operation::FieldPlace { .. })
    }));
    let transported = transported_entities(function, loan);
    assert!(transported.contains(&container));
    assert!(instructions.iter().any(|instruction| {
        matches!(instruction.operation, Operation::ContainerLength { owner }
            if transported.contains(&owner))
    }));
    assert!(instructions.iter().any(|instruction| {
        matches!(instruction.operation, Operation::BorrowEnd { loan }
            if transported.contains(&EntityId::Loan(loan)))
    }));

    let [EntityId::Place(element_place)] = element.results.as_slice() else {
        panic!("element instruction must form a place");
    };
    let read = instructions.iter().find(|instruction| {
        matches!(instruction.operation, Operation::Read { source: crate::ssa::model::PlaceAccess::Place(place) } if place == *element_place)
    }).expect("one Copyable element read");
    assert_eq!(read.block, element.block);
    let absent = instructions
        .iter()
        .find(|instruction| matches!(instruction.operation, Operation::NullableNull { .. }))
        .expect("one bounds failure value");
    assert!(function.blocks.iter().any(|block| {
        matches!(block.terminator.as_ref().map(|terminator| &terminator.kind),
            Some(TerminatorKind::Conditional { when_true, when_false, .. })
            if when_true.target == read.block && when_false.target == absent.block)
    }));

    super::verify::verify_program(&program).expect("field lookup SSA validates");
    crate::llvm::render_verified_program(&program).expect("field lookup LLVM validates");
}

#[test]
fn get_or_null_result_error_ends_receiver_loan_before_dropping_the_owner() {
    use crate::ssa::unit_lower_test_support as support;

    let mut sources = SourceMap::new();
    let (result_id, result) = support::parsed(
        &mut sources,
        "result.ko",
        include_str!("../../../lang-std/koven/core/result.ko"),
    );
    let (app_id, app) = support::parsed(
        &mut sources,
        "index_result.ko",
        r#"package app
fun index(ok: Boolean): Result<Int, Int> {
    if (ok) { return Ok(0) }
    return Err(73)
}
fun make(): List<Int> = listOf(7)
fun read(ok: Boolean): Result<Int, Int> {
    val value = make().getOrNull(index(ok)?)
    if (value == null) { return Ok(-1) }
    return Ok(value)
}
"#,
    );
    let inputs = [
        SourceUnitInput::new("std", "koven/core/result.ko", result_id, &result),
        SourceUnitInput::new("app", "app/Main.ko", app_id, &app),
    ];
    let (mut environment, types) = standard_environments();
    environment
        .authorize_builtin_source(&sources, result_id)
        .unwrap();
    let (names, typed, owned) = support::analyze(&sources, &inputs, &environment, &types);
    let (program, entry) = super::unit_lower::lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types,
        &typed,
        &owned,
        support::declaration(&names, "app", "read"),
    )
    .expect("verified index propagation");
    let module = program.module(entry.module()).unwrap();
    let function = module.function(entry).unwrap();

    let call_result = |name| {
        let id = support::declaration(&names, "app", name);
        let declaration = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|item| item.id() == id)
            .unwrap();
        let span = app.ast().items().get(declaration.root()).unwrap().span();
        let callee = module
            .functions
            .iter()
            .find(|function| function.origin.span() == span)
            .unwrap();
        function
            .instructions
            .iter()
            .find(|instruction| {
                matches!(instruction.operation, Operation::DirectCall { callee: id, .. } if id == callee.id)
            })
            .expect("direct call in index lookup")
            .results[0]
    };
    let EntityId::Value(owner) = call_result("make") else {
        panic!("make returns the temporary owner");
    };
    let place = function
        .instructions
        .iter()
        .find(|item| item.operation == Operation::RootPlace { owner })
        .expect("temporary receiver place");
    let EntityId::Place(place) = place.results[0] else {
        panic!("temporary receiver place identity");
    };
    let loan = function
        .instructions
        .iter()
        .find(|instruction| {
            instruction.operation
                == Operation::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                }
        })
        .expect("actual receiver shared borrow");
    let loans = transported_entities(function, loan.results[0]);
    let owners = transported_entities(function, EntityId::Value(owner));
    let index_results = transported_entities(function, call_result("index"));

    let mut drops = 0;
    let mut error_returns = 0;
    for (drop_at, drop) in function.instructions.iter().enumerate() {
        if !matches!(drop.operation, Operation::Drop { owner } if owners.contains(&EntityId::Value(owner)))
        {
            continue;
        }
        drops += 1;
        assert_eq!(function.instructions[..drop_at].iter().filter(|instruction| {
            instruction.block == drop.block
                && matches!(instruction.operation, Operation::BorrowEnd { loan } if loans.contains(&EntityId::Loan(loan)))
        }).count(), 1, "exact receiver loan ends before its owner is dropped");
        if matches!(
            &function.blocks[drop.block.index()].terminator.as_ref().unwrap().kind,
            TerminatorKind::Return { values }
                if matches!(values.as_slice(), [value] if index_results.contains(&EntityId::Value(*value)))
        ) {
            error_returns += 1;
        }
    }
    assert_eq!(drops, 2, "one receiver drop on each side of propagation");
    assert_eq!(
        error_returns, 1,
        "the Err edge returns the original carrier"
    );
    super::verify::verify_program(&program).expect("index propagation SSA validates");
    crate::llvm::render_verified_program(&program).expect("index propagation LLVM validates");
}
