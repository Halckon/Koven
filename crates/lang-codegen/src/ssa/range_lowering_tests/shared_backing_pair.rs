//! Ordinary production proof of both actual retirements sharing one live backing.
use super::*;
use crate::native_tests::boxed_enum_tests::{
    assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
};

#[test]
fn ordinary_shared_backing_range_pair_has_distinct_retirements() {
    let source = r#"package app
        import koven.algorithms.take
        import koven.algorithms.drop
        fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun read(v: View<Int>): Unit { for (item in v) {
            if (item == 7) { println("seven") } else if (item == 9) { println("nine") } else { println("wrong") }
        } }
        fun compare(a: View<Int>, b: View<Int>): Unit { read(a); read(b) }
        fun main(): Unit {
            val xs = listOf(7, 9)
            val n: Int = 1
            compare(take(id(xs), n), drop(id(xs), n))
        }"#;
    for (input, mirror) in [
        (source.to_owned(), false),
        (
            source.replace(
                "take(id(xs), n), drop(id(xs), n)",
                "drop(id(xs), n), take(id(xs), n)",
            ),
            true,
        ),
    ] {
        let (program, entry) = lower_pair(&input, mirror);
        let module = program.module(entry.module()).unwrap();
        let body = module.function(entry).unwrap();
        let [EntityId::Value(owner)] = body
            .instructions
            .iter()
            .find_map(|inst| {
                matches!(inst.operation, Operation::ContainerConstruct { .. })
                    .then_some(inst.results.as_slice())
            })
            .unwrap()
        else {
            panic!("actual List")
        };
        let borrows: Vec<_> = body
            .instructions
            .iter()
            .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::BorrowCall { source, .. }, [EntityId::Loan(result)]) => {
                    Some((inst.id.index(), *source, *result))
                }
                _ => None,
            })
            .collect();
        let ranges: Vec<_> = body
            .instructions
            .iter()
            .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (
                    Operation::RangeCall { source, callee, .. },
                    [EntityId::Value(view), EntityId::Loan(protection)],
                ) => Some((
                    inst.id.index(),
                    *source,
                    *view,
                    *protection,
                    module.function(*callee).unwrap().name.as_str(),
                )),
                _ => None,
            })
            .collect();
        let [_, _] = borrows.as_slice() else {
            panic!("two actual borrow calls")
        };
        let [_, _] = ranges.as_slice() else {
            panic!("two actual standard Range calls")
        };
        assert_ne!(borrows[0].1, borrows[1].1);
        assert_ne!(borrows[0].2, borrows[1].2);
        assert_ne!(ranges[0].2, ranges[1].2);
        assert_ne!(ranges[0].3, ranges[1].3);
        assert!(
            borrows[0].0 < ranges[0].0 && ranges[0].0 < borrows[1].0 && borrows[1].0 < ranges[1].0
        );
        let call = body
            .instructions
            .iter()
            .find(|inst| {
                matches!(inst.operation, Operation::DirectCall { callee, .. }
            if module.function(callee).unwrap().name.contains("compare"))
            })
            .unwrap();
        let Operation::DirectCall { arguments, .. } = &call.operation else {
            unreachable!()
        };
        let [EntityId::Loan(a), EntityId::Loan(b)] = arguments.as_slice() else {
            panic!("two distinct descriptor arguments")
        };
        assert_ne!(a, b);
        let root_of = |loan| {
            let place = body
                .instructions
                .iter()
                .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                    (Operation::BorrowBegin { place, .. }, [EntityId::Loan(result)])
                        if *result == loan =>
                    {
                        Some(*place)
                    }
                    _ => None,
                })
                .unwrap();
            body.instructions
                .iter()
                .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                    (Operation::RootPlace { owner }, [EntityId::Place(result)])
                        if *result == place =>
                    {
                        Some(*owner)
                    }
                    _ => None,
                })
                .unwrap()
        };
        let position = |op| {
            let rows: Vec<_> = body
                .instructions
                .iter()
                .filter(|inst| inst.operation == op)
                .collect();
            let [only] = rows.as_slice() else {
                panic!("exactly one {op:?}")
            };
            only.id.index()
        };
        let drop = position(Operation::Drop { owner: *owner });
        for (i, arg) in [a, b].into_iter().enumerate() {
            let (_, root, returned) = borrows[i];
            let (_, source, view, protection, callee) = ranges[i];
            assert!(callee.contains(if (i == 0) != mirror { "take" } else { "drop" }));
            assert_eq!(root_of(root), *owner);
            assert_eq!(source, returned);
            assert_eq!(root_of(*arg), view);
            let order = [
                call.id.index(),
                position(Operation::BorrowEnd { loan: *arg }),
                position(Operation::RangeEnd {
                    view,
                    source: protection,
                }),
                position(Operation::BorrowEnd { loan: returned }),
                position(Operation::BorrowEnd { loan: root }),
                drop,
            ];
            assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
            eprintln!(
                "mirror={mirror}, operand={i}, observe/range/source/shared List drop={order:?}"
            );
        }
        assert!(
            position(Operation::BorrowEnd { loan: borrows[1].1 })
                < position(Operation::BorrowEnd { loan: *a }),
            "the later operand is completely retired before the earlier operand"
        );
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if !mirror {
            let output = run_counted_allocations_in_order(&llvm, &[0]);
            assert_success(&output, b"seven\nnine\n");
        }
    }
}

fn lower_pair(source: &str, reverse: bool) -> (Program, FunctionId) {
    use lang_frontend::ownership_checking::{RangeUseSite, UnitLoanTarget};
    let mut sources = SourceMap::new();
    let (p, standard) = crate::ssa::unit_lower_test_support::parsed(
        &mut sources,
        "ranges.ko",
        include_str!("../../../../lang-std/koven/algorithms/ranges.ko"),
    );
    let (q, application) =
        crate::ssa::unit_lower_test_support::parsed(&mut sources, "main.ko", source);
    let mut inputs = [
        SourceUnitInput::new("std", "koven/algorithms/ranges.ko", p, &standard),
        SourceUnitInput::new("app", "app/main.ko", q, &application),
    ];
    if reverse {
        inputs.reverse();
    }
    let (environment, mut types) = standard_environments();
    types.authorize_range_source(&sources, p).unwrap();
    types.authorize_range_extension_source(&sources, p).unwrap();
    let (names, typed, owned) =
        crate::ssa::unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
    let [first, second] = owned.ownership().borrow_results().range_uses() else {
        panic!("exact two certified range providers");
    };
    let [RangeUseSite::Call(a), RangeUseSite::Call(b)] = [first.site(), second.site()] else {
        panic!("two synchronous handoffs");
    };
    assert_eq!(a, b);
    assert_eq!(first.origin(), second.origin());
    assert!(matches!(first.origin(), UnitLoanTarget::Place(place) if place.is_root()));
    assert_ne!(first.expression(), second.expression());
    let [Some(a), Some(b)] = [first.upstream_source_loan(), second.upstream_source_loan()] else {
        panic!("two real provider source loans");
    };
    assert_ne!(a.call(), b.call());
    assert_ne!(a.argument(), b.argument());
    let outcome = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types,
        &typed,
        &owned,
        crate::ssa::unit_lower_test_support::declaration(&names, "app", "main"),
    )
    .unwrap_or_else(|error| {
        panic!(
            "{error:?} {:?}",
            error.span.and_then(|s| sources.slice(s).ok())
        )
    });
    verify_program(&outcome.0).unwrap();
    outcome
}

#[test]
fn ordinary_shared_backing_range_pair_preserves_neighbor_rejections() {
    let std = include_str!("../../../../lang-std/koven/algorithms/ranges.ko");
    let source = |variant: &str| {
        format!(
            "{std}
        fun read(v: View<Int>): Unit {{}}
        fun compare(a: View<Int>, b: View<Int>): Unit {{ read(a); read(b) }}
        fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun consume(own xs: List<Int>): Unit {{}}
        fun check(): Unit {{
            val xs = listOf(7, 9)
            val n: Int = 1
            val other: Int = 1
            {variant}
        }}"
        )
    };
    for (variant, code) in [
        ("compare(take(id(xs), n), take(id(xs), n))", "L0164"),
        ("compare(take(id(xs), n), drop(id(xs), other))", "L0164"),
        ("compare(take(id(xs), n), drop(id(xs), 1))", "L0164"),
        (
            "borrow val hold = take(id(xs), n); consume(xs); compare(take(id(xs), n), drop(id(xs), n)); read(hold)",
            "L0135",
        ),
    ] {
        let src = source(variant);
        let rejected = UnitSource::analyze_with_type_environment(
            "shared-backing-negative.ko",
            &src,
            |sources, id, types| {
                types.authorize_range_source(sources, id).unwrap();
                types.authorize_range_extension_source(sources, id).unwrap();
            },
        )
        .err()
        .expect("unsupported neighboring shape");
        assert!(
            rejected
                .report
                .diagnostics
                .iter()
                .any(|(stage, diagnostic)| *stage == "ownership"
                    && diagnostic.code().to_string() == code),
            "{variant}: {rejected:?}"
        );
    }
}

const PAIRED_RANGE_RETURN_PROGRAM: &str = r#"package app
import koven.algorithms.take
fun id(xs: List<Int>): borrow List<Int> from xs = xs
fun paired(a: View<Int>, b: View<Int>, own flag: Int): Unit {}
fun consume(own xs: List<Int>): Unit {}
fun run(stop: Boolean): Unit {
    val xs = listOf(7, 9)
    val ys = listOf(17, 23)
    val n: Int = 1
    paired(take(id(xs), n), take(id(ys), n), if (stop) { return } else 1)
    consume(xs)
    consume(ys)
}
fun main(): Unit { run(true); run(false) }
"#;

#[test]
fn ordinary_carrier_pair_receipt_keeps_both_actual_terminal_dependencies() {
    use crate::ssa::unit_lower::lower_owned_unit_with_entry;
    use lang_frontend::{
        name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
        ownership_checking::{
            UnitPreflightFacts, check_compilation_unit_ownership, owned_compilation_unit_view,
        },
        type_checking::{
            UnitExpressionId, check_compilation_unit_types, complete_compilation_unit_types,
        },
    };

    for (reverse, same_root) in [(false, false), (true, false), (false, true)] {
        let source_text = if same_root {
            PAIRED_RANGE_RETURN_PROGRAM.replace("take(id(ys), n), if", "take(id(xs), n), if")
        } else {
            PAIRED_RANGE_RETURN_PROGRAM.to_owned()
        };
        let mut sources = SourceMap::new();
        let parse = crate::ssa::unit_lower_test_support::parsed;
        let (p, provider) = parse(
            &mut sources,
            "ranges.ko",
            include_str!("../../../../lang-std/koven/algorithms/ranges.ko"),
        );
        let (q, app) = parse(&mut sources, "main.ko", &source_text);
        let mut inputs = [
            SourceUnitInput::new("std", "koven/algorithms/ranges.ko", p, &provider),
            SourceUnitInput::new("app", "app/main.ko", q, &app),
        ];
        if reverse {
            inputs.reverse();
        }
        let (environment, mut types) = standard_environments();
        types.authorize_range_source(&sources, p).unwrap();
        types.authorize_range_extension_source(&sources, p).unwrap();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let source = index
            .source_units()
            .iter()
            .find(|unit| unit.source_id() == q)
            .unwrap()
            .id();
        let locate = |needle: &str| {
            let mut matches = app
                .ast()
                .expressions()
                .iter()
                .filter(|(_, node)| sources.slice(node.span()).ok() == Some(needle));
            let (found, _) = matches.next().unwrap();
            assert!(matches.next().is_none());
            UnitExpressionId::new(source, found)
        };
        let entry = index
            .declarations()
            .iter()
            .find(|decl| decl.source_unit() == source && decl.name() == "main")
            .unwrap()
            .id();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let raw = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        complete_compilation_unit_types(&sources, &inputs, &names, &types, &raw).unwrap();
        let typed = raw.validate().unwrap();
        let owned =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        if same_root {
            assert!(
                owned
                    .diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == "L0164")
            );
            continue;
        }
        let call = locate("paired(take(id(xs), n), take(id(ys), n), if (stop) { return } else 1)");
        let leaf = [locate("take(id(xs), n)"), locate("take(id(ys), n)")];
        let exit = locate("return");
        let proof = owned
            .paired_range_retirement(call)
            .unwrap_or_else(|| panic!("missing pair: {:?}", owned.diagnostics()));
        assert!(
            !proof.is_mixed(),
            "homogeneous Range receipts stay distinct"
        );
        assert_eq!(proof.exit(), exit);
        assert_eq!(
            proof.children().each_ref().map(|loan| loan.argument()),
            leaf
        );
        assert!(owned.paired_range_retirement(leaf[1]).is_none());
        let ownership = owned.validate().unwrap();
        let unit =
            owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &ownership)
                .unwrap();
        let (program, entry) =
            lower_owned_unit_with_entry(&unit, entry).expect("ordinary pair must lower");
        crate::ssa::verify::verify_program(&program).unwrap();
        let span =
            |id: UnitExpressionId| app.ast().expressions().get(id.expression()).unwrap().span();
        assert_carrier_pair_cleanup(&program, entry, leaf.map(span), span(exit), false);
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}

pub(in crate::ssa) fn assert_carrier_pair_cleanup(
    program: &Program,
    entry: FunctionId,
    ranges: [lang_frontend::source::Span; 2],
    exit: lang_frontend::source::Span,
    same_backing: bool,
) {
    assert_carrier_pair_cleanup_for(program, entry, ranges, exit, same_backing, "run");
}

fn assert_carrier_pair_cleanup_for(
    program: &Program,
    entry: FunctionId,
    ranges: [lang_frontend::source::Span; 2],
    exit: lang_frontend::source::Span,
    same_backing: bool,
    name: &str,
) {
    use std::collections::{BTreeMap, BTreeSet};
    let module = program.module(entry.module()).unwrap();
    let main = module.function(entry).unwrap();
    let callee = main
        .instructions
        .iter()
        .find_map(|instruction| match instruction.operation {
            Operation::DirectCall { callee, .. }
                if module.function(callee).unwrap().name.contains(name) =>
            {
                Some(callee)
            }
            _ => None,
        })
        .expect("actual caller-selected run");
    let run = module.function(callee).unwrap();
    let [branch] = run
        .blocks
        .iter()
        .filter_map(|block| {
            let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &block.terminator.as_ref()?.kind
            else {
                return None;
            };
            Some((block, when_true, when_false))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one real branch in run")
    };
    let (prefix, early, normal) = branch;
    let prefix = prefix
        .instructions
        .iter()
        .map(|id| run.instruction(*id).unwrap())
        .collect::<Vec<_>>();
    let root_of = |loan: LoanId| {
        let [place] = prefix
            .iter()
            .filter_map(|instruction| match &instruction.operation {
                Operation::BorrowBegin { place, .. }
                    if instruction.results == [EntityId::Loan(loan)] =>
                {
                    Some(*place)
                }
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual borrow origin")
        };
        let [owner] = prefix
            .iter()
            .filter_map(|instruction| match &instruction.operation {
                Operation::RootPlace { owner }
                    if instruction.results == [EntityId::Place(place)] =>
                {
                    Some(*owner)
                }
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual borrowed owner")
        };
        owner
    };
    let descriptor = ranges.map(|span| {
        let [carrier] = prefix.iter().filter(|instruction| {
            instruction.origin.span() == span && matches!(instruction.operation, Operation::RangeCall { .. })
        }).collect::<Vec<_>>()[..] else { panic!("unique emitted RangeCall at qualified carrier {span:?}") };
        let [EntityId::Value(view), EntityId::Loan(protection)] = carrier.results.as_slice() else {
            panic!("actual carrier returns view and protection")
        };
        let Operation::RangeCall { source: forward, .. } = carrier.operation else { unreachable!() };
        let [source] = prefix.iter().filter_map(|instruction| match &instruction.operation {
            Operation::BorrowCall { source, .. } if instruction.results == [EntityId::Loan(forward)] => Some(*source),
            _ => None,
        }).collect::<Vec<_>>()[..] else { panic!("unique actual forwarding result") };
        let owner = root_of(source);
        assert!(prefix.iter().any(|instruction| {
            instruction.results == [EntityId::Value(owner)] &&
                matches!(instruction.operation, Operation::ContainerConstruct { .. })
        }));
        let [metadata] = prefix.iter().filter_map(|instruction| match (&instruction.operation, instruction.results.as_slice()) {
            (Operation::BorrowBegin { place, .. }, [EntityId::Loan(metadata)])
                if prefix.iter().any(|definition| definition.results == [EntityId::Place(*place)] &&
                    matches!(definition.operation, Operation::RootPlace { owner } if owner == *view)) => Some(*metadata),
            _ => None,
        }).collect::<Vec<_>>()[..] else { panic!("one actual view metadata loan") };
        [EntityId::Value(owner), EntityId::Value(*view), EntityId::Loan(*protection), EntityId::Loan(metadata), EntityId::Loan(forward), EntityId::Loan(source)]
    });
    assert_eq!(descriptor[0][0] == descriptor[1][0], same_backing);
    assert!(
        descriptor[0][1..]
            .iter()
            .all(|entity| !descriptor[1].contains(entity))
    );

    for (edge, taking_return) in [(early, true), (normal, false)] {
        let mut edge = edge;
        let mut aliases = BTreeMap::<EntityId, EntityId>::new();
        let mut seen = BTreeSet::new();
        let mut actions = Vec::<(&str, usize)>::new();
        let origin =
            |aliases: &BTreeMap<_, _>, entity| aliases.get(&entity).copied().unwrap_or(entity);
        loop {
            assert!(seen.insert(edge.target), "bounded exact branch, no cycle");
            let block = run.block(edge.target).unwrap();
            assert_eq!(block.parameters.len(), edge.arguments.len());
            let transported = block
                .parameters
                .iter()
                .copied()
                .zip(
                    edge.arguments
                        .iter()
                        .map(|&argument| origin(&aliases, argument)),
                )
                .collect::<Vec<_>>();
            aliases.extend(transported);
            for &id in &block.instructions {
                let inst = run.instruction(id).unwrap();
                let read = |entity| origin(&aliases, entity);
                match &inst.operation {
                    Operation::RangeEnd { view, source } => {
                        let i = descriptor
                            .iter()
                            .position(|row| {
                                row[1] == read(EntityId::Value(*view))
                                    && row[2] == read(EntityId::Loan(*source))
                            })
                            .expect("matching actual view/protection");
                        actions.push(("range", i));
                    }
                    Operation::BorrowEnd { loan } => {
                        let loan = read(EntityId::Loan(*loan));
                        let (i, label) = descriptor
                            .iter()
                            .enumerate()
                            .find_map(|(i, row)| {
                                [(3, "metadata"), (4, "forward"), (5, "source")]
                                    .into_iter()
                                    .find_map(|(slot, label)| {
                                        (row[slot] == loan).then_some((i, label))
                                    })
                            })
                            .expect("only real acquired metadata/forward/source ends");
                        actions.push((label, i));
                    }
                    Operation::Drop { owner } => {
                        let i = descriptor
                            .iter()
                            .position(|row| row[0] == read(EntityId::Value(*owner)))
                            .expect("original List Drop");
                        actions.push(("drop", i));
                    }
                    Operation::DirectCall {
                        callee,
                        arguments,
                        receiver: None,
                    } => {
                        let name = &module.function(*callee).unwrap().name;
                        let read_args = arguments.iter().copied().map(read).collect::<Vec<_>>();
                        if name.contains("paired") {
                            let [left, right, EntityId::Value(_)] = read_args.as_slice() else {
                                panic!("exact normal dispatch ABI")
                            };
                            assert_eq!([*left, *right], [descriptor[0][3], descriptor[1][3]]);
                            actions.push(("paired", 0));
                        } else if name.contains("consume") {
                            let [root] = read_args.as_slice() else {
                                panic!("one actual consuming operand")
                            };
                            let i = descriptor
                                .iter()
                                .position(|row| row[0] == *root)
                                .expect("original owner moved into consume");
                            actions.push(("consume", i));
                        } else {
                            panic!("unexpected dispatch on verified exact branch: {name}");
                        }
                    }
                    _ => {}
                }
            }
            let terminal = block.terminator.as_ref().unwrap();
            match &terminal.kind {
                TerminatorKind::Branch(next) => edge = next,
                TerminatorKind::Return { values } => {
                    assert!(values.is_empty());
                    if taking_return {
                        assert_eq!(terminal.origin.span(), exit);
                    }
                    break;
                }
                other => panic!("unexpected branch shape: {other:?}"),
            }
        }
        eprintln!("actual branch cleanup return={taking_return}: {actions:?}");
        let terminal = if taking_return { "drop" } else { "consume" };
        let first_owner = actions
            .iter()
            .position(|(label, _)| *label == terminal)
            .unwrap();
        assert!(
            !actions[first_owner..]
                .iter()
                .any(|(label, _)| matches!(*label, "metadata" | "range" | "forward" | "source"))
        );
        if taking_return {
            assert_eq!(
                actions
                    .iter()
                    .filter(|(label, _)| *label == "drop")
                    .map(|(_, i)| *i)
                    .collect::<Vec<_>>(),
                if same_backing { &[0][..] } else { &[1, 0][..] }
            );
            assert!(
                !actions
                    .iter()
                    .any(|(label, _)| matches!(*label, "paired" | "consume"))
            );
        } else {
            assert_eq!(actions.first(), Some(&("paired", 0)));
            assert_eq!(
                actions
                    .iter()
                    .filter(|(label, _)| *label == "paired")
                    .count(),
                1
            );
            assert!(!actions.iter().any(|(label, _)| *label == "drop"));
            assert_eq!(
                actions
                    .iter()
                    .filter(|(label, _)| *label == "consume")
                    .map(|(_, i)| *i)
                    .collect::<Vec<_>>(),
                if same_backing { &[0][..] } else { &[0, 1][..] }
            );
        }
        for i in 0..2 {
            let end = if taking_return { "drop" } else { "consume" };
            let order = ["metadata", "range", "forward", "source", end].map(|label| {
                let member = if same_backing && label == end { 0 } else { i };
                let [position] = actions
                    .iter()
                    .enumerate()
                    .filter_map(|(pos, &event)| (event == (label, member)).then_some(pos))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one {label} of pair member {i}: {actions:?}")
                };
                position
            });
            assert!(
                order.windows(2).all(|pair| pair[0] < pair[1]),
                "actual ops: {actions:?}"
            );
        }
    }
}

// The separate SSA oracle proves the two cleanup chains. This checks their
// observable behavior through the ordinary path, with no experiment feature.
#[test]
fn ordinary_carrier_pair_releases_actual_native_backings_on_both_paths() {
    let source = PAIRED_RANGE_RETURN_PROGRAM
        .replace(
            "fun paired(a: View<Int>, b: View<Int>, own flag: Int): Unit {}",
            r#"fun paired(a: View<Int>, b: View<Int>, own flag: Int): Unit {
                if (flag == 1) {
                    for (item in a) { if (item == 7) { println("left-seven") } }
                    for (item in b) { if (item == 17) { println("right-seventeen") } }
                }
            }"#,
        )
        .replace(
            "fun consume(own xs: List<Int>): Unit {}",
            r#"fun consume(own xs: List<Int>): Unit {
                if (xs.size == 2) { println("left moved") }
                else if (xs.size == 3) { println("right moved") }
                else { println("unexpected List") }
            }"#,
        )
        .replace("listOf(17, 23)", "listOf(17, 23, 29)")
        .replace(
            "fun main(): Unit { run(true); run(false) }",
            r#"fun main(): Unit {
                run(true); println("early returned")
                run(false); println("normal returned")
            }"#,
        );
    let (program, entry) =
        crate::ssa::range_lowering_tests::unit_with_provider_order(&source, "", false);
    let module = program.module(entry.module()).unwrap();
    let main = module.function(entry).unwrap();
    let launches = main
        .instructions
        .iter()
        .filter_map(|instruction| match instruction.operation {
            Operation::DirectCall { callee, .. }
                if module.function(callee).unwrap().name.contains("run") =>
            {
                Some(callee)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [early, normal] = launches.as_slice() else {
        panic!("two actual launches")
    };
    assert_eq!(early, normal);
    let run = module.function(*early).unwrap();
    let formations = run
        .instructions
        .iter()
        .filter_map(|instruction| match &instruction.operation {
            Operation::ContainerConstruct { elements, .. } => Some(elements.len()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        formations,
        [2, 3],
        "ground allocator ordinals in the actual left/right Lists"
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations_in_order(&llvm, &[1, 0, 2, 3]);
    assert_success(
        &output,
        b"early returned\nleft-seven\nright-seventeen\nleft moved\nright moved\nnormal returned\n",
    );
}

#[test]
fn ordinary_mixed_borrow_and_range_arguments_keep_real_cleanup_on_both_paths() {
    use crate::ssa::unit_lower::lower_owned_unit_with_entry;
    use lang_frontend::{
        name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
        ownership_checking::{
            UnitPreflightFacts, check_compilation_unit_ownership, owned_compilation_unit_view,
        },
        type_checking::{
            UnitExpressionId, check_compilation_unit_types, complete_compilation_unit_types,
        },
    };
    let text = PAIRED_RANGE_RETURN_PROGRAM
        .replace("fun paired(a: View<Int>", "fun paired(a: List<Int>")
        .replace("paired(take(id(xs), n),", "paired(id(xs),");
    for (reverse, kind) in [(false, 0), (true, 0), (false, 1), (false, 2)] {
        let text = match kind {
            1 => text.replace("take(id(ys), n)", "take(id(xs), n)"),
            2 => text
                .replace("a: List<Int>, b: View<Int>", "a: View<Int>, b: List<Int>")
                .replace(
                    "paired(id(xs), take(id(ys), n),",
                    "paired(take(id(ys), n), id(xs),",
                ),
            _ => text.clone(),
        };

        let mut sources = SourceMap::new();
        let parse = crate::ssa::unit_lower_test_support::parsed;
        let (p, provider) = parse(
            &mut sources,
            "ranges.ko",
            include_str!("../../../../lang-std/koven/algorithms/ranges.ko"),
        );
        let (q, app) = parse(&mut sources, "main.ko", &text);
        let mut inputs = [
            SourceUnitInput::new("std", "koven/algorithms/ranges.ko", p, &provider),
            SourceUnitInput::new("app", "app/main.ko", q, &app),
        ];
        if reverse {
            inputs.reverse();
        }
        let (environment, mut types) = standard_environments();
        types.authorize_range_source(&sources, p).unwrap();
        types.authorize_range_extension_source(&sources, p).unwrap();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let source = index
            .source_units()
            .iter()
            .find(|unit| unit.source_id() == q)
            .unwrap()
            .id();
        let lookup = |needle| {
            let mut matches = app
                .ast()
                .expressions()
                .iter()
                .filter(|(_, node)| sources.slice(node.span()).ok() == Some(needle));
            let (expression, _) = matches.next().unwrap();
            assert!(matches.next().is_none());
            UnitExpressionId::new(source, expression)
        };
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let raw = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        complete_compilation_unit_types(&sources, &inputs, &names, &types, &raw).unwrap();
        let typed = raw.validate().unwrap();
        let owned =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        if kind != 0 {
            assert!(
                owned
                    .diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == "L0164"),
                "negative layout {kind}: {:?}",
                owned.diagnostics()
            );
            continue;
        }
        let outer = lookup("paired(id(xs), take(id(ys), n), if (stop) { return } else 1)");
        let operands = [lookup("id(xs)"), lookup("take(id(ys), n)")];
        let paired = owned
            .paired_range_retirement(outer)
            .unwrap_or_else(|| panic!("no ordinary mixed receipt: {:?}", owned.diagnostics()));
        assert!(paired.is_mixed());
        assert_eq!(
            paired.children().each_ref().map(|loan| loan.argument()),
            operands
        );
        let exit = paired.exit();
        assert!(owned.paired_range_retirement(operands[1]).is_none());
        let checked = owned.validate().unwrap();
        let unit = owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &checked)
            .unwrap();
        let entry = crate::ssa::unit_lower_test_support::declaration(&names, "app", "main");
        let (program, entry) =
            lower_owned_unit_with_entry(&unit, entry).expect("ordinary mixed route");
        let span =
            |id: UnitExpressionId| app.ast().expressions().get(id.expression()).unwrap().span();
        verify_program(&program).unwrap();
        mixed_cleanup::assert_cleanup(
            &program,
            entry,
            span(operands[0]),
            span(operands[1]),
            span(exit),
            false,
        );
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}

#[path = "shared_backing_pair/mixed_cleanup.rs"]
mod mixed_cleanup;

// The separate structural oracle checks SSA origins and exact edge cleanup.
// Here both executions use the ordinary product and actual instrumented pointers.
#[test]
fn ordinary_mixed_borrow_and_range_arguments_release_original_native_pointers() {
    let source = PAIRED_RANGE_RETURN_PROGRAM
        .replace(
            "fun paired(a: View<Int>, b: View<Int>, own flag: Int): Unit {}",
            r#"fun paired(a: List<Int>, b: View<Int>, own flag: Int): Unit {
                if (flag == 1) {
                    if (a[0] == 7) { println("left-seven") }
                    for (item in b) { if (item == 17) { println("right-seventeen") } }
                }
            }"#,
        )
        .replace("paired(take(id(xs), n),", "paired(id(xs),")
        .replace(
            "fun consume(own xs: List<Int>): Unit {}",
            r#"fun consume(own xs: List<Int>): Unit {
                if (xs.size == 2) { println("left moved") }
                else if (xs.size == 3) { println("right moved") }
                else { println("unexpected List") }
            }"#,
        )
        .replace("listOf(17, 23)", "listOf(17, 23, 29)")
        .replace(
            "fun main(): Unit { run(true); run(false) }",
            r#"fun main(): Unit {
                run(true); println("early returned")
                run(false); println("normal returned")
            }"#,
        );
    let (program, entry) =
        crate::ssa::range_lowering_tests::unit_with_provider_order(&source, "", false);
    let module = program.module(entry.module()).unwrap();
    let main = module.function(entry).unwrap();
    let invocations = main
        .instructions
        .iter()
        .filter_map(|instruction| match instruction.operation {
            Operation::DirectCall { callee, .. }
                if module.function(callee).unwrap().name.contains("run") =>
            {
                Some(callee)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [early, normal] = invocations.as_slice() else {
        panic!("two actual launches")
    };
    assert_eq!(early, normal);
    let run = module.function(*early).unwrap();
    let formations = run
        .instructions
        .iter()
        .filter_map(|instruction| match &instruction.operation {
            Operation::ContainerConstruct { elements, .. } => Some(elements.len()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        formations,
        [2, 3],
        "actual left/right List formations ground allocation ordinals"
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations_in_order(&llvm, &[1, 0, 2, 3]);
    assert_success(
        &output,
        b"early returned\nleft-seven\nright-seventeen\nleft moved\nright moved\nnormal returned\n",
    );
}

#[path = "shared_backing_pair/early_same_backing.rs"]
mod early_same_backing;

#[path = "shared_backing_pair/early_mixed_single_backing.rs"]
mod early_mixed_single_backing;

fn assert_unsealed_pair_guard(
    owned: &lang_frontend::ownership_checking::CompilationUnitOwnership,
    sources: &lang_frontend::source::SourceMap,
    app: &lang_frontend::parser::ParsedFile,
    unit: lang_frontend::name_resolution::SourceUnitId,
    variant: &str,
) {
    use lang_frontend::{ownership_checking::UnitPreflightFacts, type_checking::UnitExpressionId};
    let producers = app
        .ast()
        .expressions()
        .iter()
        .filter_map(|(id, node)| {
            (sources.slice(node.span()) == Ok("id(xs)"))
                .then_some((UnitExpressionId::new(unit, id), node.span()))
        })
        .collect::<Vec<_>>();
    assert_eq!(producers.len(), 2, "{variant}");
    let outer = app
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| {
            sources
                .slice(node.span())
                .is_ok_and(|text| text.starts_with("paired("))
                .then_some(UnitExpressionId::new(unit, id))
        })
        .expect("authored paired consumer");
    assert!(owned.paired_range_retirement(outer).is_none(), "{variant}");
    assert!(
        owned.diagnostics().iter().any(|diagnostic| {
            diagnostic.code().to_string() == "L0164"
                && producers
                    .iter()
                    .any(|(_, span)| *span == diagnostic.primary_span())
        }),
        "{variant}: {:?}",
        owned.diagnostics()
    );
    assert!(owned.borrow_results().range_uses().is_empty(), "{variant}");
    assert!(owned.borrow_results().call_uses().is_empty(), "{variant}");
    assert!(owned.borrow_call_transports().is_empty(), "{variant}");
    for (producer, _) in producers {
        assert!(
            owned.return_borrow_retirements_at(producer).is_empty(),
            "{variant}"
        );
    }
}
