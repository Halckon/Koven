//! Resolve the actual mixed List/View SSA operands, not occurrence IDs.
use super::*;
use lang_frontend::source::Span;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn assert_cleanup(
    program: &Program,
    entry: FunctionId,
    left_span: Span,
    right_span: Span,
    return_span: Span,
    same_backing: bool,
) {
    let module = program.module(entry.module()).unwrap();
    let main = module.function(entry).unwrap();
    let [early, normal] = main
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::DirectCall { callee, .. }
                if module.function(callee).unwrap().name.contains("run") =>
            {
                Some(callee)
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact two actual run calls")
    };
    assert_eq!(early, normal);
    let run = module.function(early).unwrap();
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
        panic!("one actual conditional")
    };
    let (prefix, early, normal) = branch;
    let prefix = prefix
        .instructions
        .iter()
        .map(|id| run.instruction(*id).unwrap())
        .collect::<Vec<_>>();
    let owner_of = |loan| {
        let [place] = prefix
            .iter()
            .filter_map(|inst| match inst.operation {
                Operation::BorrowBegin { place, .. } if inst.results == [EntityId::Loan(loan)] => {
                    Some(place)
                }
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual root borrow")
        };
        let [owner] = prefix
            .iter()
            .filter_map(|inst| match inst.operation {
                Operation::RootPlace { owner } if inst.results == [EntityId::Place(place)] => {
                    Some(owner)
                }
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual root place")
        };
        owner
    };
    let [(left_source, left_child)] = prefix
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::BorrowCall { source, .. }, [EntityId::Loan(child)])
                if inst.origin.span() == left_span =>
            {
                Some((*source, *child))
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one BorrowCall at the actual left source")
    };
    let [(right_forward, view, protection)] = prefix
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (
                Operation::RangeCall { source, .. },
                [EntityId::Value(view), EntityId::Loan(protection)],
            ) if inst.origin.span() == right_span => Some((*source, *view, *protection)),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one RangeCall at the actual right source")
    };
    let [right_source] = prefix
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::BorrowCall { source, .. }
                if inst.results == [EntityId::Loan(right_forward)] =>
            {
                Some(source)
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one original right source")
    };
    let [metadata] = prefix.iter().filter_map(|inst| match inst.results.as_slice() {
        [EntityId::Loan(loan)] if matches!(inst.operation, Operation::BorrowBegin { place, .. }
            if prefix.iter().any(|definition| definition.results == [EntityId::Place(place)]
                && matches!(definition.operation, Operation::RootPlace { owner } if owner == view))) => Some(*loan),
        _ => None,
    }).collect::<Vec<_>>()[..] else { panic!("one actual borrowed metadata loan") };
    let roots = [owner_of(left_source), owner_of(right_source)].map(EntityId::Value);
    assert_eq!(roots[0] == roots[1], same_backing);
    for root in roots {
        assert!(prefix.iter().any(|inst| inst.results == [root]
            && matches!(inst.operation, Operation::ContainerConstruct { .. })));
    }
    let ends = [
        (metadata, "right metadata"),
        (right_forward, "right forward"),
        (right_source, "right source"),
        (left_child, "left child"),
        (left_source, "left source"),
    ];
    assert_eq!(
        ends.iter()
            .map(|(loan, _)| *loan)
            .collect::<BTreeSet<_>>()
            .len(),
        5
    );

    for (mut edge, is_early) in [(early, true), (normal, false)] {
        let mut aliases = BTreeMap::<EntityId, EntityId>::new();
        let mut visited = BTreeSet::new();
        let mut actions = Vec::new();
        let origin = |aliases: &BTreeMap<_, _>, id| aliases.get(&id).copied().unwrap_or(id);
        loop {
            assert!(visited.insert(edge.target));
            let block = run.block(edge.target).unwrap();
            assert_eq!(block.parameters.len(), edge.arguments.len());
            let incoming = block
                .parameters
                .iter()
                .copied()
                .zip(edge.arguments.iter().map(|&id| origin(&aliases, id)))
                .collect::<Vec<_>>();
            aliases.extend(incoming);
            let read = |id| origin(&aliases, id);
            for &inst in &block.instructions {
                match &run.instruction(inst).unwrap().operation {
                    Operation::BorrowEnd { loan } => {
                        let label = ends
                            .iter()
                            .find_map(|&(initial, label)| {
                                (read(EntityId::Loan(*loan)) == EntityId::Loan(initial))
                                    .then_some(label)
                            })
                            .expect("a real earlier loan, not guessed from order");
                        actions.push(label);
                    }
                    Operation::RangeEnd {
                        view: active,
                        source,
                    } => {
                        assert_eq!(read(EntityId::Value(*active)), EntityId::Value(view));
                        assert_eq!(read(EntityId::Loan(*source)), EntityId::Loan(protection));
                        actions.push("right range");
                    }
                    Operation::Drop { owner } => {
                        let id = read(EntityId::Value(*owner));
                        if id == roots[0] {
                            actions.push("drop left");
                        } else if id == roots[1] {
                            actions.push("drop right");
                        } else {
                            panic!("unexpected Drop {id:?}");
                        }
                    }
                    Operation::DirectCall {
                        callee,
                        arguments,
                        receiver: None,
                    } => {
                        let name = &module.function(*callee).unwrap().name;
                        let operands = arguments.iter().copied().map(read).collect::<Vec<_>>();
                        if name.contains("paired") {
                            let [left, right, EntityId::Value(_)] = operands.as_slice() else {
                                panic!("actual mixed ABI")
                            };
                            assert_eq!(*left, EntityId::Loan(left_child));
                            assert_eq!(*right, EntityId::Loan(metadata));
                            actions.push("dispatch");
                        } else if name.contains("consume") {
                            if operands == [roots[0]] {
                                actions.push("move left");
                            } else if operands == [roots[1]] {
                                actions.push("move right");
                            } else {
                                panic!("consume did not receive an original List: {operands:?}");
                            }
                        } else {
                            panic!("unexpected call {name}");
                        }
                    }
                    Operation::DirectCall { .. } => panic!("no receiver in this exact shape"),
                    _ => {}
                }
            }
            let terminal = block.terminator.as_ref().unwrap();
            match &terminal.kind {
                TerminatorKind::Branch(next) => edge = next,
                TerminatorKind::Return { values } => {
                    assert!(values.is_empty());
                    if is_early {
                        assert_eq!(terminal.origin.span(), return_span);
                    }
                    break;
                }
                other => panic!("unexpected terminal: {other:?}"),
            }
        }
        let retire = [
            "right metadata",
            "right range",
            "right forward",
            "right source",
            "left child",
            "left source",
        ];
        let expected = if is_early {
            retire
                .into_iter()
                .chain(
                    if same_backing {
                        &["drop left"][..]
                    } else {
                        &["drop right", "drop left"][..]
                    }
                    .iter()
                    .copied(),
                )
                .collect::<Vec<_>>()
        } else {
            std::iter::once("dispatch")
                .chain(retire)
                .chain(
                    if same_backing {
                        &["move left"][..]
                    } else {
                        &["move left", "move right"][..]
                    }
                    .iter()
                    .copied(),
                )
                .collect()
        };
        eprintln!("actual mixed branch early={is_early}: {actions:?}");
        assert_eq!(actions, expected);
    }
}

#[test]
fn ordinary_conditional_carrier_real_producer_reuses_verified_builder() {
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
    const ARGS: &str = "id(xs), if (stop) { return } else take(id(ys), n)";
    let text = PAIRED_RANGE_RETURN_PROGRAM
        .replace(
            "fun paired(a: View<Int>, b: View<Int>, own flag: Int): Unit {}",
            r#"fun paired(a: List<Int>, b: View<Int>): Unit {
                if (a[0] == 7) { println("left-seven") }
                for (item in b) { if (item == 17) { println("right-seventeen") } }
            }"#,
        )
        .replace(
            "take(id(xs), n), take(id(ys), n), if (stop) { return } else 1",
            ARGS,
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
    for (reverse, case) in [(false, 0), (true, 0), (false, 1), (false, 3)] {
        let text = match case {
            1 => text.replace("take(id(ys), n)", "take(id(xs), n)"),
            3 => text.replace("if (stop) { return } else", "if (stop) { 0; return } else"),
            _ => text.clone(),
        };
        let mut sources = SourceMap::new();
        let parse = crate::ssa::unit_lower_test_support::parsed;
        let (p, provider) = parse(
            &mut sources,
            "ranges.ko",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../lang-std/koven/algorithms/ranges.ko"
            )),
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
        let raw_ownership =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        if case != 0 {
            assert!(
                raw_ownership
                    .diagnostics()
                    .iter()
                    .any(|diagnostic| diagnostic.code().to_string() == "L0164")
            );
            assert!(raw_ownership.validate().is_err());
            continue;
        }
        let checked = raw_ownership.validate().expect("ordinary exact ownership");
        let outer = lookup("paired(id(xs), if (stop) { return } else take(id(ys), n))");
        let control = lookup("if (stop) { return } else take(id(ys), n)");
        let exit = lookup("return");
        let carrier = lookup("take(id(ys), n)");
        let unit = owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &checked)
            .unwrap();
        let left = lookup("id(xs)");
        let proof = unit.ownership().conditional_range_custody(outer).unwrap();
        assert_eq!(proof.operands(), [left, control, carrier]);
        assert_eq!(proof.early_exit(), exit);
        assert!(
            unit.ownership()
                .conditional_range_custody(carrier)
                .is_none()
        );
        assert!(
            unit.ownership()
                .conditional_range_custody(control)
                .is_none()
        );
        let entry = crate::ssa::unit_lower_test_support::declaration(&names, "app", "main");
        let (program, entry) =
            lower_owned_unit_with_entry(&unit, entry).expect("ordinary exact backend");
        inspect_between_operand_operations(
            &program,
            entry,
            &app,
            [left, exit, lookup("id(ys)"), carrier],
        );
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if !reverse {
            let module = program.module(entry.module()).unwrap();
            let main = module.function(entry).unwrap();
            let runs = main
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
            let [first, second] = runs.as_slice() else {
                panic!("both real run invocations")
            };
            assert_eq!(first, second);
            let run = module.function(*first).unwrap();
            let formations = run
                .instructions
                .iter()
                .filter_map(|i| match &i.operation {
                    Operation::ContainerConstruct { elements, .. } => Some(elements.len()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(formations, [2, 3], "real allocations order by source");
            let output = run_counted_allocations_in_order(&llvm, &[1, 0, 2, 3]);
            assert_success(&output, b"early returned\nleft-seven\nright-seventeen\nleft moved\nright moved\nnormal returned\n");
            eprintln!("ordinary native: four actual pointers each released once in [1,0,2,3]");
        }
    }
}

fn inspect_between_operand_operations(
    program: &Program,
    entry: FunctionId,
    app: &lang_frontend::parser::ParsedFile,
    ids: [lang_frontend::type_checking::UnitExpressionId; 4],
) {
    let [left, exit, right_source, carrier] =
        ids.map(|id| app.ast().expressions().get(id.expression()).unwrap().span());
    let module = program.module(entry.module()).unwrap();
    let run = module
        .functions
        .iter()
        .find(|f| f.name.contains("run"))
        .unwrap();
    let [prefix] = run
        .blocks
        .iter()
        .filter(|b| {
            b.terminator
                .as_ref()
                .is_some_and(|t| matches!(t.kind, TerminatorKind::Conditional { .. }))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual conditional")
    };
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &prefix.terminator.as_ref().unwrap().kind
    else {
        unreachable!()
    };
    let collect = |mut edge: crate::ssa::model::Edge| {
        let mut seen = BTreeSet::new();
        let mut trace = Vec::new();
        let mut aliases = BTreeMap::new();
        loop {
            assert!(seen.insert(edge.target));
            let block = run.block(edge.target).unwrap();
            assert_eq!(block.parameters.len(), edge.arguments.len());
            for (&local, &incoming) in block.parameters.iter().zip(&edge.arguments) {
                let original = aliases.get(&incoming).copied().unwrap_or(incoming);
                assert!(aliases.insert(local, original).is_none());
            }
            trace.extend(
                block
                    .instructions
                    .iter()
                    .map(|id| run.instruction(*id).unwrap()),
            );
            let terminator = block.terminator.as_ref().unwrap();
            match &terminator.kind {
                TerminatorKind::Branch(next) => edge = next.clone(),
                TerminatorKind::Return { values } => {
                    assert!(values.is_empty());
                    break (trace, aliases, terminator.origin.span());
                }
                other => panic!("unexpected actual path terminator {other:?}"),
            }
        }
    };
    let prefix = prefix
        .instructions
        .iter()
        .map(|id| run.instruction(*id).unwrap())
        .collect::<Vec<_>>();
    let (early, early_aliases, origin) = collect(when_true.clone());
    let (normal, normal_aliases, _) = collect(when_false.clone());
    let read_normal = |id| normal_aliases.get(&id).copied().unwrap_or(id);
    assert_eq!(origin, exit);
    let borrow = |ops: &[&crate::ssa::model::Instruction], at| {
        let [(source, child)] = ops
            .iter()
            .filter_map(|i| match (&i.operation, i.results.as_slice()) {
                (Operation::BorrowCall { source, .. }, [EntityId::Loan(child)])
                    if i.origin.span() == at =>
                {
                    Some((*source, *child))
                }
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact actual BorrowCall at {at:?}")
        };
        (EntityId::Loan(source), EntityId::Loan(child))
    };
    let (left_source, left_child) = borrow(&prefix, left);
    let (right_source, right_child) = borrow(&normal, right_source);
    let owner_of = |ops: &[&crate::ssa::model::Instruction], loan| {
        let [place] = ops
            .iter()
            .filter_map(|i| match i.operation {
                Operation::BorrowBegin { place, .. } if i.results == [loan] => Some(place),
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual borrow begin for {loan:?}")
        };
        let [owner] = ops
            .iter()
            .filter_map(|i| match i.operation {
                Operation::RootPlace { owner } if i.results == [EntityId::Place(place)] => {
                    Some(owner)
                }
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual place for {place:?}")
        };
        EntityId::Value(owner)
    };
    let left_owner = owner_of(&prefix, left_source);
    let right_owner = read_normal(owner_of(&normal, right_source));
    assert_ne!(left_owner, right_owner);
    for owner in [left_owner, right_owner] {
        assert!(
            prefix.iter().any(|i| i.results == [owner]
                && matches!(i.operation, Operation::ContainerConstruct { .. }))
        );
    }
    let [(view, protection, count)] = normal
        .iter()
        .filter_map(|i| match (&i.operation, i.results.as_slice()) {
            (
                Operation::RangeCall {
                    source, arguments, ..
                },
                [EntityId::Value(view), EntityId::Loan(protection)],
            ) if i.origin.span() == carrier
                && read_normal(EntityId::Loan(*source)) == right_child =>
            {
                let [backing, count @ EntityId::Loan(_)] = arguments.as_slice() else {
                    panic!("actual take ABI")
                };
                assert_eq!(read_normal(*backing), right_child);
                Some((*view, *protection, *count))
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual RangeCall over the right child")
    };
    let [metadata] =
        normal
            .iter()
            .filter_map(|i| {
                match (&i.operation, i.results.as_slice()) {
        (Operation::BorrowBegin { place, .. }, [EntityId::Loan(metadata)])
            if normal.iter().any(|d| d.results == [EntityId::Place(*place)]
                && matches!(d.operation, Operation::RootPlace { owner } if owner == view)) =>
                    Some(EntityId::Loan(*metadata)),
        _ => None,
    }
            })
            .collect::<Vec<_>>()[..]
    else {
        panic!("one loan on the actual Range metadata")
    };

    let path = |ops: &[&crate::ssa::model::Instruction], aliases: &BTreeMap<EntityId, EntityId>| {
        let read = |id| aliases.get(&id).copied().unwrap_or(id);
        let mut actions = Vec::new();
        for i in ops {
            match &i.operation {
                Operation::BorrowEnd { loan } => {
                    let operand = read(EntityId::Loan(*loan));
                    let name = [
                        (left_child, "left child end"),
                        (left_source, "left source end"),
                        (right_child, "right child end"),
                        (right_source, "right source end"),
                        (metadata, "metadata end"),
                        (count, "count end"),
                    ]
                    .into_iter()
                    .find_map(|(id, name)| (id == operand).then_some(name))
                    .unwrap_or_else(|| panic!("unexpected actual loan end {operand:?}"));
                    actions.push(name);
                }
                Operation::RangeEnd { view: v, source } => {
                    assert_eq!(read(EntityId::Value(*v)), EntityId::Value(view));
                    assert_eq!(read(EntityId::Loan(*source)), EntityId::Loan(protection));
                    actions.push("range end");
                }
                Operation::Drop { owner } => match read(EntityId::Value(*owner)) {
                    origin if origin == left_owner => actions.push("drop left"),
                    origin if origin == right_owner => actions.push("drop right"),
                    other => panic!("unexpected dropped owner {other:?}"),
                },
                Operation::DirectCall {
                    callee,
                    receiver: None,
                    arguments,
                } => {
                    let name = &module.function(*callee).unwrap().name;
                    let args = arguments.iter().copied().map(read).collect::<Vec<_>>();
                    if name.contains("paired") {
                        assert_eq!(args, [left_child, metadata]);
                        actions.push("dispatch");
                    } else if name.contains("consume") {
                        match args.as_slice() {
                            [owner] if *owner == left_owner => actions.push("move left"),
                            [owner] if *owner == right_owner => actions.push("move right"),
                            _ => panic!("wrong actual consumed owner {args:?}"),
                        }
                    } else {
                        panic!("unexpected DirectCall {name}");
                    }
                }
                Operation::BorrowCall { .. } => actions.push("right borrow call"),
                Operation::RangeCall { .. } => actions.push("right range call"),
                _ => {}
            }
        }
        actions
    };
    let early = path(&early, &early_aliases);
    let normal = path(&normal, &normal_aliases);
    assert_eq!(
        early,
        [
            "left child end",
            "left source end",
            "drop right",
            "drop left"
        ]
    );
    assert_eq!(
        normal,
        [
            "right borrow call",
            "right range call",
            "count end",
            "dispatch",
            "metadata end",
            "range end",
            "right child end",
            "right source end",
            "left child end",
            "left source end",
            "move left",
            "move right",
        ]
    );
    eprintln!("actual ID-qualified early/normal cleanup: {early:?} / {normal:?}");
}

#[path = "mixed_cleanup/reverse_cleanup.rs"]
mod reverse_cleanup;

#[test]
fn ordinary_range_first_before_conditional_list_borrow() {
    ordinary_range_first(false);
}

#[cfg(target_os = "macos")]
#[test]
fn ordinary_range_first_native_releases_original_owners_per_path() {
    ordinary_range_first(true);
}

fn ordinary_range_first(native: bool) {
    use crate::ssa::unit_lower::lower_owned_unit_with_entry;
    use lang_frontend::{
        name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitPreflightFacts, check_compilation_unit_ownership,
            owned_compilation_unit_view,
        },
        type_checking::{
            UnitExpressionId, check_compilation_unit_types, complete_compilation_unit_types,
        },
    };
    const APP: &str = r#"package app
import koven.algorithms.take
fun id(xs: List<Int>): borrow List<Int> from xs = xs
fun paired(a: View<Int>, b: List<Int>): Unit {}
fun consume(own xs: List<Int>): Unit {}
fun inspect(view: View<Int>): Unit {}
fun inspectList(list: List<Int>): Unit {}
fun realOwned(stop: Boolean): Unit {
    inspectList(if (stop) { listOf(31) } else listOf(41))
}
fun separate(): Unit {
    val zs = listOf(31, 41)
    inspect(take(id(zs), 1))
    consume(zs)
}
fun run(stop: Boolean): Unit {
    val xs = listOf(7, 9)
    val ys = listOf(17, 23)
    val n: Int = 1
    paired(take(id(xs), n), if (stop) { return } else id(ys))
    consume(xs)
    consume(ys)
}
fun main(): Unit { run(true); run(false) }
"#;
    const OUTER: &str = "paired(take(id(xs), n), if (stop) { return } else id(ys))";
    const WRAPPER: &str = "if (stop) { return } else id(ys)";
    let native_app;
    let (app_text, variants): (_, &[(bool, u8)]) = if native {
        native_app = APP
            .replace(
                "fun paired(a: View<Int>, b: List<Int>): Unit {}",
                r#"fun paired(a: View<Int>, b: List<Int>): Unit {
                    for (item in a) { if (item == 7) { println("left-seven") } }
                    if (b[0] == 17) { println("right-seventeen") }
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
        (native_app.as_str(), &[(false, 0)])
    } else {
        (APP, &[(false, 0), (true, 0), (false, 1), (false, 2)])
    };
    for &(reverse, variant) in variants {
        let text = match variant {
            1 => app_text.replace("else id(ys)", "else id(xs)"),
            2 => app_text.replace("if (stop) { return } else", "if (stop) { 0; return } else"),
            _ => app_text.to_owned(),
        };
        let mut sources = SourceMap::new();
        let parse = crate::ssa::unit_lower_test_support::parsed;
        let (sid, provider) = parse(
            &mut sources,
            "ranges.ko",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../lang-std/koven/algorithms/ranges.ko"
            )),
        );
        let (aid, app) = parse(&mut sources, "main.ko", &text);
        let mut inputs = [
            SourceUnitInput::new("std", "koven/algorithms/ranges.ko", sid, &provider),
            SourceUnitInput::new("app", "app/main.ko", aid, &app),
        ];
        if reverse {
            inputs.reverse();
        }
        let (environment, mut types) = standard_environments();
        types.authorize_range_source(&sources, sid).unwrap();
        types
            .authorize_range_extension_source(&sources, sid)
            .unwrap();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let source = index
            .source_units()
            .iter()
            .find(|unit| unit.source_id() == aid)
            .unwrap()
            .id();
        let lookup = |text| {
            let [(id, _)] = app
                .ast()
                .expressions()
                .iter()
                .filter(|(_, node)| sources.slice(node.span()).ok() == Some(text))
                .collect::<Vec<_>>()[..]
            else {
                panic!("expected one {text}")
            };
            UnitExpressionId::new(source, id)
        };
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let raw = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        complete_compilation_unit_types(&sources, &inputs, &names, &types, &raw).unwrap();
        let typed = raw.validate().unwrap();
        let raw =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        if variant != 0 {
            let seen: Vec<_> = raw
                .diagnostics()
                .iter()
                .map(|row| {
                    (
                        row.code().to_string(),
                        sources.slice(row.primary_span()).unwrap(),
                    )
                })
                .collect();
            assert!(seen.contains(&("L0164".into(), "id(xs)")));
            assert!(seen.contains(&(
                "L0163".into(),
                if variant == 1 { "id(xs)" } else { "id(ys)" }
            )));
            assert!(raw.validate().is_err());
            continue;
        }
        let checked = raw.validate().expect("ordinary reverse proof");
        let carrier = lookup("take(id(xs), n)");
        let decoy = lookup("take(id(zs), 1)");
        let outer = lookup(OUTER);
        let wrapper = lookup(WRAPPER);
        let exit = lookup("return");
        let right = lookup("id(ys)");
        let owned_if = lookup("if (stop) { listOf(31) } else listOf(41)");
        let owned_call = lookup("inspectList(if (stop) { listOf(31) } else listOf(41))");
        let drops = checked.ownership().drops();
        assert!(
            !drops
                .iter()
                .any(|row| row.point() == UnitDropPoint::CallReturn(outer)
                    && row.target() == UnitDropTarget::Temporary(wrapper))
        );
        assert_eq!(
            drops
                .iter()
                .filter(|row| row.point() == UnitDropPoint::CallReturn(owned_call)
                    && row.target() == UnitDropTarget::Temporary(owned_if))
                .count(),
            1
        );
        assert_eq!(
            typed.types().expression_type(carrier),
            typed.types().expression_type(decoy)
        );
        let unit = owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &checked)
            .unwrap();
        let seal = unit.ownership().conditional_range_custody(outer).unwrap();
        assert_eq!(seal.operands(), [carrier, wrapper, right]);
        assert_eq!(seal.early_exit(), exit);
        assert!(seal.range_first().is_some() && seal.early_left().is_none());
        assert!(unit.ownership().conditional_range_custody(decoy).is_none());
        assert!(
            unit.ownership()
                .conditional_range_custody(wrapper)
                .is_none()
        );
        let entry = crate::ssa::unit_lower_test_support::declaration(&names, "app", "main");
        let (program, entry) =
            lower_owned_unit_with_entry(&unit, entry).expect("ordinary verified reverse SSA");
        let ids = [lookup("id(xs)"), carrier, exit, right, outer];
        reverse_cleanup::inspect(
            &program,
            entry,
            ids.map(|id| app.ast().expressions().get(id.expression()).unwrap().span()),
        );
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry)
            .expect("ordinary LLVM");
        if native {
            let module = program.module(entry.module()).unwrap();
            let runs = module
                .function(entry)
                .unwrap()
                .instructions
                .iter()
                .filter_map(|inst| match inst.operation {
                    Operation::DirectCall { callee, .. }
                        if module.function(callee).unwrap().name.contains("run") =>
                    {
                        Some(callee)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            let [early, normal] = runs.as_slice() else {
                panic!("two real run invocations");
            };
            assert_eq!(early, normal);
            let formations = module
                .function(*early)
                .unwrap()
                .instructions
                .iter()
                .filter_map(|inst| match &inst.operation {
                    Operation::ContainerConstruct { elements, .. } => Some(elements.len()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(
                formations,
                [2, 3],
                "original List allocations by real source identity"
            );
            let output = run_counted_allocations_in_order(&llvm, &[1, 0, 2, 3]);
            assert_success(&output, b"early returned\nleft-seven\nright-seventeen\nleft moved\nright moved\nnormal returned\n");
            eprintln!(
                "ordinary Range-first native: four original pointers freed once in [1,0,2,3]"
            );
        }
    }
}

#[path = "mixed_cleanup/range_first_history.rs"]
mod range_first_history;
