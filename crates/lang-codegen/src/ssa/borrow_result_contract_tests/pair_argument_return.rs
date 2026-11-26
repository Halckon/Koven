use super::*;
use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{LoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget},
};

const SOURCE: &str = r#"
fun id(xs: List<Int>): borrow List<Int> from xs = xs
fun consumePair(xs: List<Int>, ys: List<Int>, own n: Int): Unit {
    if (xs.size == 2 && ys.size == 3 && n == 1) { println("pair") }
}
fun consume(own xs: List<Int>): Unit {}
fun run(stop: Boolean): Unit {
    val xs = listOf(7, 9)
    val ys = listOf(10, 11, 12)
    consumePair(id(xs), id(ys), if (stop) { return } else 1)
    consume(xs)
    consume(ys)
}
fun entry(): Unit { run(true); run(false) }
"#;

#[test]
fn two_distinct_list_arguments_share_one_early_return_without_dispatch() {
    assert_two_distinct_list_argument_paths(SOURCE, PairOwners::Locals);
}

fn entry_owned_list_pair_source() -> String {
    SOURCE
        .replace(
            "fun run(stop: Boolean): Unit {\n    val xs = listOf(7, 9)",
            "fun run(stop: Boolean, own xs: List<Int>): Unit {",
        )
        .replace(
            "run(true); run(false)",
            "run(true, listOf(7, 9)); run(false, listOf(7, 9))",
        )
}

#[test]
fn paired_return_cleans_real_owned_formal_after_local_owner() {
    assert_two_distinct_list_argument_paths(
        &entry_owned_list_pair_source(),
        PairOwners::OneFormal(0),
    );
}

fn right_entry_owned_list_pair_source() -> String {
    SOURCE
        .replace(
            "fun run(stop: Boolean): Unit {",
            "fun run(stop: Boolean, own ys: List<Int>): Unit {",
        )
        .replace("    val ys = listOf(10, 11, 12)\n", "")
        .replace(
            "run(true); run(false)",
            "run(true, listOf(10, 11, 12)); run(false, listOf(10, 11, 12))",
        )
}

#[test]
fn paired_return_right_formal_separates_drop_order_from_argument_loans() {
    assert_two_distinct_list_argument_paths(
        &right_entry_owned_list_pair_source(),
        PairOwners::OneFormal(1),
    );
}

#[derive(Clone, Copy)]
enum PairOwners {
    Locals,
    StringFactories { same_declaration: bool },
    OneFormal(usize),
    TwoFormals { right_declared_first: bool },
}

fn both_entry_owned_list_pair_source(right_declared_first: bool) -> String {
    let (formals, actuals) = if right_declared_first {
        (
            "own ys: List<Int>, own xs: List<Int>",
            "listOf(10, 11, 12), listOf(7, 9)",
        )
    } else {
        (
            "own xs: List<Int>, own ys: List<Int>",
            "listOf(7, 9), listOf(10, 11, 12)",
        )
    };
    SOURCE
        .replace(
            "fun run(stop: Boolean): Unit {",
            &format!("fun run(stop: Boolean, {formals}): Unit {{"),
        )
        .replace("    val xs = listOf(7, 9)\n", "")
        .replace("    val ys = listOf(10, 11, 12)\n", "")
        .replace(
            "run(true); run(false)",
            &format!("run(true, {actuals}); run(false, {actuals})"),
        )
}

#[test]
fn paired_return_two_formals_follow_actual_declarations_not_argument_order() {
    for right_declared_first in [true, false] {
        assert_two_distinct_list_argument_paths(
            &both_entry_owned_list_pair_source(right_declared_first),
            PairOwners::TwoFormals {
                right_declared_first,
            },
        );
    }
}

const STRING_FACTORY_PAIR: &str = r#"
fun freshLeft(): List<String> { return listOf("left payload".clone()) }
fun freshRight(): List<String> { return listOf("right payload".clone()) }
fun id(xs: List<String>): borrow List<String> from xs = xs
fun consumePair(xs: List<String>, ys: List<String>, own n: Int): Unit {
    if (n == 1) {
        for (item in xs) { println(item) }
        for (item in ys) { println(item) }
    }
}
fun consume(own xs: List<String>): Unit { println("moved") }
fun run(stop: Boolean): Unit {
    val xs = freshLeft()
    val ys = freshRight()
    consumePair(id(xs), id(ys), if (stop) { return } else 1)
    consume(xs)
    consume(ys)
}
fun entry(): Unit { run(true); println("early returned"); run(false); println("normal returned") }
"#;

#[test]
fn paired_string_lists_retire_each_owned_payload_before_its_container() {
    assert_two_distinct_list_argument_paths(
        STRING_FACTORY_PAIR,
        PairOwners::StringFactories {
            same_declaration: false,
        },
    );
}

#[test]
fn paired_string_lists_keep_two_owners_when_one_factory_is_called_twice() {
    let source = STRING_FACTORY_PAIR.replace("val ys = freshRight()", "val ys = freshLeft()");
    assert_two_distinct_list_argument_paths(
        &source,
        PairOwners::StringFactories {
            same_declaration: true,
        },
    );
}

#[test]
fn paired_string_lists_require_authenticated_factories_and_distinct_roots() {
    for source in [
        STRING_FACTORY_PAIR.replace("id(ys), if", "id(xs), if"),
        STRING_FACTORY_PAIR.replace(
            "val ys = freshRight()",
            r#"val ys = listOf("right payload".clone())"#,
        ),
        STRING_FACTORY_PAIR
            .replace("fun freshRight()", "fun freshRight(tag: Int)")
            .replace("val ys = freshRight()", "val ys = freshRight(1)"),
    ] {
        assert_ne!(source, STRING_FACTORY_PAIR);
        let rejected = UnitSource::analyze("pair-string-factory-closed.ko", &source)
            .err()
            .expect("outside the exact independent FactoryOnly pair");
        assert!(
            rejected
                .report
                .diagnostics
                .iter()
                .any(|(stage, diagnostic)| {
                    *stage == "ownership" && diagnostic.code().to_string() == "L0164"
                }),
            "{rejected:?}"
        );
    }
}

fn assert_two_distinct_list_argument_paths(source: &str, owners: PairOwners) {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("pair-early-return.ko", source)
        } else {
            UnitSource::analyze("pair-early-return.ko", source)
        }
        .expect("ordinary paired handoff succeeds without test support");
        unit.assert_frontend_clean();
        let normals = unit.ownership().borrow_call_transports();
        let [first, second] = normals else {
            panic!("two real ordinary consumer transports: {normals:?}");
        };
        let ast = unit.parsed().ast();
        let rendered = |id: lang_frontend::type_checking::UnitExpressionId| {
            let span = ast.expressions().get(id.expression()).unwrap().span();
            unit.sources().slice(span).unwrap()
        };
        let [left, right] = if rendered(first.ended_loans()[0].argument()) == "id(xs)" {
            [first, second]
        } else {
            [second, first]
        };
        let [lx, ls] = left.ended_loans();
        let [ry, rs] = right.ended_loans();
        assert_eq!(rendered(lx.argument()), "id(xs)");
        assert_eq!(rendered(ry.argument()), "id(ys)");
        assert_eq!(lx.call(), ry.call());
        assert_ne!(ls.call(), rs.call());
        assert_eq!(lx.argument(), ls.call());
        assert_eq!(ry.argument(), rs.call());
        let backing = |target: &UnitLoanTarget| match target {
            UnitLoanTarget::Place(place) if place.is_root() => place.root(),
            _ => panic!("real local owner target: {target:?}"),
        };
        let [x, y] = [backing(ls.target()), backing(rs.target())];
        assert_ne!(x, y);
        assert_eq!(lx.target(), ls.target());
        assert_eq!(ry.target(), rs.target());
        assert!(
            [lx, ls, ry, rs]
                .iter()
                .all(|loan| loan.kind() == LoanKind::Shared)
        );
        let [a] = unit.ownership().return_borrow_retirements_at(ls.call()) else {
            panic!("one exact producer-keyed retirement for the left operand");
        };
        let [b] = unit.ownership().return_borrow_retirements_at(rs.call()) else {
            panic!("one exact producer-keyed retirement for the right operand");
        };
        assert_eq!(a.ended_loans(), [lx, ls]);
        assert_eq!(b.ended_loans(), [ry, rs]);
        assert_eq!(a.peer(), Some(rs.call()));
        assert_eq!(b.peer(), Some(ls.call()));
        assert_eq!(a.control(), b.control());
        assert_eq!(a.exit(), b.exit());
        assert_eq!(rendered(a.exit()), "return");
        assert!(a.member_receiver().is_none() && b.member_receiver().is_none());
        for (proof, owner) in [(a, x), (b, y)] {
            assert_eq!(proof.owner_drop().target(), UnitDropTarget::Named(owner));
            assert_eq!(
                proof.owner_drop().point(),
                UnitDropPoint::ControlTransfer(a.exit())
            );
        }
        let (program, entry) = unit
            .lower_entry(unit.declaration("entry", SymbolKind::Function))
            .unwrap_or_else(|error| panic!("ordinary SSA, rooted={rooted}: {error:?}"));
        verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module
            .functions
            .iter()
            .find(|f| f.name.contains("run"))
            .unwrap();
        let roots = run
            .instructions
            .iter()
            .filter_map(|inst| {
                let Operation::BorrowCall { source, .. } = inst.operation else {
                    return None;
                };
                let [child @ EntityId::Loan(_)] = inst.results.as_slice() else {
                    panic!("actual borrowed result");
                };
                let place = run
                    .instructions
                    .iter()
                    .find_map(|begin| match begin.operation {
                        Operation::BorrowBegin { place, .. }
                            if begin.results == [EntityId::Loan(source)] =>
                        {
                            Some(place)
                        }
                        _ => None,
                    })
                    .unwrap();
                let owner = run
                    .instructions
                    .iter()
                    .find_map(|root| match root.operation {
                        Operation::RootPlace { owner }
                            if root.results == [EntityId::Place(place)] =>
                        {
                            Some(owner)
                        }
                        _ => None,
                    })
                    .unwrap();
                Some([*child, EntityId::Loan(source), EntityId::Value(owner)])
            })
            .collect::<Vec<_>>();
        let [left, right] = roots.as_slice() else {
            panic!("two actual evaluated prefix calls");
        };
        assert_ne!(left[2], right[2]);
        if let PairOwners::OneFormal(formal_operand) = owners {
            let [EntityId::Loan(_), entry_owner @ EntityId::Value(_)] =
                run.blocks[0].parameters.as_slice()
            else {
                panic!("the Bool borrow and the declared owned List formal are distinct");
            };
            assert_eq!(
                roots[formal_operand][2], *entry_owner,
                "the actual transferred entry slot, not a temporary copy"
            );
            assert!(
                run.instructions.iter().any(|inst| matches!(
                    inst.operation,
                    Operation::ContainerConstruct { .. }
                ) && inst.results
                    == [roots[1 - formal_operand][2]]),
                "the other operand uses a genuinely independent local List"
            );
        }

        if let PairOwners::TwoFormals {
            right_declared_first,
        } = owners
        {
            let [
                EntityId::Loan(_),
                first @ EntityId::Value(_),
                second @ EntityId::Value(_),
            ] = run.blocks[0].parameters.as_slice()
            else {
                panic!("one shared Boolean and two actual independent Value formals");
            };
            assert_eq!(
                [left[2], right[2]],
                if right_declared_first {
                    [*second, *first]
                } else {
                    [*first, *second]
                }
            );
            assert!(
                run.instructions
                    .iter()
                    .all(|inst| !matches!(inst.operation, Operation::ContainerConstruct { .. })),
                "the caller must move in the two original owners, not construct substitutes"
            );
        }

        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &run.blocks[0].terminator.as_ref().unwrap().kind
        else {
            panic!("actual argument split");
        };
        for (mut edge, normal) in [(when_true, false), (when_false, true)] {
            let mut entities = [left[0], left[1], left[2], right[0], right[1], right[2]];
            let mut events = Vec::new();
            let mut returned = false;
            for _ in &run.blocks {
                let block = run.block(edge.target).unwrap();
                for entity in &mut entities {
                    let previous = *entity;
                    let mut matches = edge
                        .arguments
                        .iter()
                        .zip(&block.parameters)
                        .filter_map(|(actual, form)| (previous == *actual).then_some(*form));
                    if let Some(form) = matches.next() {
                        *entity = form;
                    }
                    assert!(matches.next().is_none());
                }
                for id in &block.instructions {
                    let inst = run.instruction(*id).unwrap();
                    match &inst.operation {
                        Operation::BorrowEnd { loan } => {
                            if let Some(i) =
                                entities.iter().position(|x| *x == EntityId::Loan(*loan))
                            {
                                events.push(i);
                            }
                        }
                        Operation::Drop { owner } => {
                            if let Some(i) =
                                entities.iter().position(|x| *x == EntityId::Value(*owner))
                            {
                                events.push(i);
                            }
                        }
                        Operation::DirectCall {
                            callee,
                            receiver: None,
                            arguments,
                        } => {
                            let name = &module.function(*callee).unwrap().name;
                            if name.contains("consumePair") {
                                assert_eq!(arguments[..2], [entities[0], entities[3]]);
                                events.push(6);
                            } else if name.contains("consume") {
                                let [owner] = arguments.as_slice() else {
                                    panic!("one moved owner");
                                };
                                events.push(if *owner == entities[2] {
                                    7
                                } else {
                                    assert_eq!(*owner, entities[5]);
                                    8
                                });
                            }
                        }
                        _ => {}
                    }
                }
                match &block.terminator.as_ref().unwrap().kind {
                    TerminatorKind::Branch(next) => edge = next,
                    TerminatorKind::Return { .. } => {
                        returned = true;
                        break;
                    }
                    _ => panic!("unexpected control in bounded return path"),
                }
            }
            assert!(returned);
            if normal {
                assert_eq!(events, [6, 3, 4, 0, 1, 7, 8]);
            } else {
                // Compare independent obligations: reverse argument retirement;
                // reverse lexical owner order; neither owner may drop before its
                // own source loan ends. Do not assume the relative position of
                // the first owner drop against the other independent loan.
                assert_eq!(events.len(), 6, "no dispatch/move or duplicate early end");
                let loan_events: Vec<_> = events
                    .iter()
                    .copied()
                    .filter(|event| matches!(event, 0 | 1 | 3 | 4))
                    .collect();
                assert_eq!(loan_events, [3, 4, 0, 1]);
                let owner_events: Vec<_> = events
                    .iter()
                    .copied()
                    .filter(|event| matches!(event, 2 | 5))
                    .collect();
                assert_eq!(
                    owner_events,
                    match owners {
                        PairOwners::OneFormal(1)
                        | PairOwners::TwoFormals {
                            right_declared_first: true,
                        } => [2, 5],
                        _ => [5, 2],
                    }
                );
                let pos = |event| events.iter().position(|e| *e == event).unwrap();
                assert!(pos(1) < pos(2) && pos(4) < pos(5), "{events:?}");
            }
        }
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if let PairOwners::StringFactories { same_declaration } = owners {
            let other = if same_declaration {
                "freshLeft"
            } else {
                "freshRight"
            };
            let left_site = assert_string_factory_owns_clone(module, run, roots[0][2], "freshLeft");
            let right_site = assert_string_factory_owns_clone(module, run, roots[1][2], other);
            assert_eq!(left_site.source_id(), right_site.source_id());
            assert!(
                left_site.end() <= right_site.start(),
                "one declaration still produces two actual separately owned call results"
            );
            if !rooted {
                use crate::native_tests::boxed_enum_tests::{
                    assert_success, run_counted_allocations_in_order,
                };
                // Each physical factory allocates the String, then its List.
                // Early: right payload/List, left payload/List, no consumer.
                // Normal: actual left/right observe and moves, then each once.
                assert_success(
                    &run_counted_allocations_in_order(&llvm, &[2, 3, 0, 1, 4, 5, 6, 7]),
                    if same_declaration {
                        b"early returned\nleft payload\nleft payload\nmoved\nmoved\nnormal returned\n"
                    } else {
                        b"early returned\nleft payload\nright payload\nmoved\nmoved\nnormal returned\n"
                    },
                );
            }
        }
    }
}

fn assert_string_factory_owns_clone(
    module: &Module,
    caller: &Function,
    owner: EntityId,
    name: &str,
) -> lang_frontend::source::Span {
    let (delegated, call_site) = caller
        .instructions
        .iter()
        .find_map(|inst| {
            if inst.results == [owner]
                && let Operation::DirectCall {
                    callee,
                    receiver: None,
                    arguments,
                } = &inst.operation
            {
                assert!(arguments.is_empty());
                Some((module.function(*callee).unwrap(), inst.origin.span()))
            } else {
                None
            }
        })
        .expect("the borrowed List is the exact returned factory owner");
    assert!(delegated.name.contains(name));
    let [cloned] = delegated
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::StringClone { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one real owned clone");
    };
    let [EntityId::Value(payload)] = cloned.results.as_slice() else {
        panic!("actual String allocation");
    };
    let list = delegated
        .instructions
        .iter()
        .find(|inst| {
            matches!(&inst.operation, Operation::ContainerConstruct { elements, .. }
            if elements == &[*payload])
        })
        .expect("the exact List owner embeds the heap String");
    let [EntityId::Value(returned)] = list.results.as_slice() else {
        panic!("actual List Value");
    };
    assert!(cloned.id.index() < list.id.index());
    assert!(delegated.blocks.iter().any(|block| matches!(
        &block.terminator.as_ref().unwrap().kind,
        TerminatorKind::Return { values } if values == &[*returned]
    )));
    call_site
}

// Exercise only the physical release/dispatch behavior. The other exact test
// supplies the structural CFG/provenance checks and need not run again.
#[test]
fn two_distinct_list_argument_return_runs_both_edges_and_releases_each_owner() {
    let source = with_observable_owner_moves(SOURCE).replace(
        "fun entry(): Unit { run(true); run(false) }",
        r#"fun entry(): Unit {
                run(true); println("early returned")
                run(false); println("normal returned")
            }"#,
    );
    assert_paired_return_native(
        &source,
        &[1, 0, 2, 3],
        b"early returned\npair\nleft moved\nright moved\nnormal returned\n",
    );
}

#[test]
fn paired_right_owned_formal_releases_local_then_entry_on_both_paths() {
    let source = with_observable_owner_moves(&right_entry_owned_list_pair_source()).replace(
        "fun entry(): Unit { run(true, listOf(10, 11, 12)); run(false, listOf(10, 11, 12)) }",
        r#"fun entry(): Unit {
            val earlyRight = listOf(10, 11, 12)
            println("early right formed")
            run(true, earlyRight); println("early returned")
            val normalRight = listOf(10, 11, 12)
            println("normal right formed")
            run(false, normalRight); println("normal returned")
        }"#,
    );
    // The caller's List forms before run creates its independent local List.
    // Each allocation is tracked by its real malloc pointer, not by stdout.
    // The early branch retires local then formal despite reversed argument
    // loan release order; the normal branch moves local then formal as well.
    assert_paired_return_native(
        &source, &[1, 0, 3, 2],
        b"early right formed\nearly returned\nnormal right formed\npair\nleft moved\nright moved\nnormal returned\n",
    );
}

fn with_observable_owner_moves(source: &str) -> String {
    source.replace(
        "fun consume(own xs: List<Int>): Unit {}",
        r#"fun consume(own xs: List<Int>): Unit {
                if (xs.size == 2) { println("left moved") }
                else if (xs.size == 3) { println("right moved") }
                else { println("unexpected List") }
            }"#,
    )
}

fn assert_paired_return_native(source: &str, frees: &[usize], stdout: &[u8]) {
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};
    let unit = UnitSource::analyze("pair-return-native.ko", source)
        .expect("ordinary exact dual-List source builds a genuine owned product");
    let (program, entry) = unit
        .lower_entry(unit.declaration("entry", SymbolKind::Function))
        .expect("ordinary assembly consumes the actual joint proof");
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    assert_success(&run_counted_allocations_in_order(&llvm, frees), stdout);
}

#[test]
fn paired_borrow_return_rejects_aliasing_or_changed_terminal_shape() {
    for source in [
        SOURCE.replace("id(ys), if", "id(xs), if"),
        SOURCE.replace(
            "    consume(xs)\n    consume(ys)",
            "    consume(ys)\n    consume(xs)",
        ),
        SOURCE.replace(
            "if (stop) { return } else 1",
            "if (stop) { return } else 1 + 2",
        ),
    ] {
        let rejection = UnitSource::analyze("pair-return-closed.ko", &source)
            .err()
            .expect("ordinary paired receipt must reject without its exact joint identity");
        assert!(
            rejection
                .report
                .diagnostics
                .iter()
                .any(|(stage, diagnostic)| {
                    *stage == "ownership" && diagnostic.code().to_string() == "L0164"
                }),
            "{rejection:?}"
        );
    }
}

#[test]
fn paired_return_formal_scope_rejects_shared_or_same_root() {
    let exact = entry_owned_list_pair_source();
    for altered in [
        exact.replace(
            "own xs: List<Int>): Unit {\n    val ys",
            "xs: List<Int>): Unit {\n    val ys",
        ),
        exact.replace("id(ys), if", "id(xs), if"),
    ] {
        assert_ne!(altered, exact);
        let rejected = UnitSource::analyze("pair-return-formal-negative.ko", &altered)
            .err()
            .expect("not an independent owned formal and local root");
        assert!(
            rejected
                .report
                .diagnostics
                .iter()
                .any(|(stage, diagnostic)| {
                    *stage == "ownership" && diagnostic.code().to_string() == "L0164"
                }),
            "{rejected:?}"
        );
    }
}

#[test]
fn paired_return_right_formal_requires_independent_ownership() {
    let source = right_entry_owned_list_pair_source();
    for altered in [
        source.replace("own ys: List<Int>", "ys: List<Int>"),
        source.replace("id(ys), if", "id(xs), if"),
        source.replace(
            "    consume(xs)\n    consume(ys)",
            "    consume(ys)\n    consume(xs)",
        ),
    ] {
        assert_ne!(source, altered);
        let rejected = UnitSource::analyze("pair-right-formal-closed.ko", &altered)
            .err()
            .expect("not the exact independent owned formal and local pair");
        assert!(
            rejected
                .report
                .diagnostics
                .iter()
                .any(|(stage, diagnostic)| {
                    *stage == "ownership" && diagnostic.code().to_string() == "L0164"
                })
        );
    }
}

#[test]
fn two_formal_pair_still_rejects_shared_formal_or_one_reused_source() {
    let source = both_entry_owned_list_pair_source(true);
    for altered in [
        source.replace("own ys: List<Int>", "ys: List<Int>"),
        source.replace("id(ys), if", "id(xs), if"),
    ] {
        assert_ne!(source, altered);
        let rejected = UnitSource::analyze("pair-two-formal-closed.ko", &altered)
            .err()
            .expect("not two distinct owned declarations");
        assert!(
            rejected
                .report
                .diagnostics
                .iter()
                .any(|(stage, diagnostic)| {
                    *stage == "ownership" && diagnostic.code().to_string() == "L0164"
                }),
            "{rejected:?}"
        );
    }
}
