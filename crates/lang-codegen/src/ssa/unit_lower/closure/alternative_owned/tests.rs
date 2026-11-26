use super::*;
use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;

const SOURCE: &str = r#"fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, flag: Boolean, flags: List<Int>) {
    var base: move () -> Unit = move { read(xs) }
    var f: move () -> Unit = move {}
    var g: move () -> Unit = move {}
    if (flag) { f = move { base() } } else { g = move { base() } }
    var outer: move () -> Unit = move { val first = f()
val second = g() }
    for (_ in flags) {}
    val used = outer()
}"#;

fn analyze(rooted: bool, source: &str) -> UnitSource {
    let unit = if rooted {
        UnitSource::analyze_rooted("alternative-owned.ko", source)
    } else {
        UnitSource::analyze("alternative-owned.ko", source)
    }
    .unwrap();
    unit.assert_frontend_clean();
    unit
}

fn scopes(unit: &UnitSource) -> Vec<UnitStatementId> {
    let ast = unit.parsed().ast();
    let source = unit.names().names().index().source_units()[0].id();
    unit.parsed()
        .roots()
        .iter()
        .filter_map(|&id| {
            let Item::Function { form, .. } = ast.items().get(id).ok()?.payload() else {
                return None;
            };
            match form {
                FunctionForm::ImplicitUnitBlock(body)
                | FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    ..
                } => Some(UnitStatementId::new(source, *body)),
                _ => None,
            }
        })
        .collect()
}

#[test]
fn exact_alternative_owned_default_original_and_scope_budget() {
    for rooted in [false, true] {
        let unit = analyze(rooted, SOURCE);
        assert_eq!(
            scopes(&unit)
                .iter()
                .filter(|&&id| unit.ownership().alternative_owned_terminal(id).is_some())
                .count(),
            1
        );
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let caller = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let outer: Vec<_> = caller
            .instructions
            .iter()
            .filter_map(|inst| match &inst.operation {
                Operation::ClosureConstruct {
                    closure,
                    thunk,
                    captures,
                } if captures.len() == 2 => Some((*closure, *thunk)),
                _ => None,
            })
            .collect();
        let [left, right] = outer.as_slice() else {
            panic!("two concrete outer plans");
        };
        assert_ne!(left.0, right.0);
        assert_ne!(left.1, right.1);

        let (_, body) = SOURCE.split_once("\n").unwrap();
        let mut many = String::from("fun read(xs: List<Int>) {}\n");
        for i in 0..4 {
            many.push_str(&body.replace("fun run(", &format!("fun matched{i}(")));
            many.push('\n');
            many.push_str(&format!("fun unrelated{i}(flag: Boolean) {{ if (flag) {{ println(\"first\") }} else {{ println(\"second\") }} }}\n"));
        }
        let scaled = analyze(rooted, &many);
        let controls = scopes(&scaled);
        assert_eq!(controls.len(), 9);
        assert_eq!(
            controls
                .iter()
                .filter(|&&id| scaled.ownership().alternative_owned_terminal(id).is_some())
                .count(),
            4
        );
        let near = SOURCE.replace(
            "for (_ in flags) {}",
            "for (_ in flags) { println(\"not idle\") }",
        );
        let rejected = analyze(rooted, &near);
        assert!(scopes(&rejected).iter().all(|&id| {
            rejected
                .ownership()
                .alternative_owned_terminal(id)
                .is_none()
        }));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn exact_alternative_owned_terminal_native_moves_one_real_list_through_selected_outer() {
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};

    let visible = SOURCE
        .replace("fun read(xs: List<Int>) {}", "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"seven\") } else { println(\"nine\") } }")
        .replace("var f: move () -> Unit = move {}", "var f: move () -> Unit = move { println(\"thin-f\") }")
        .replace("var g: move () -> Unit = move {}", "var g: move () -> Unit = move { println(\"thin-g\") }")
        .replace("f = move { base() }", "f = move { println(\"wrapper-f\"); base() }")
        .replace("g = move { base() }", "g = move { println(\"wrapper-g\"); base() }");
    let executable = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf(7), true, listOf<Int>()); run(listOf(9), false, listOf<Int>()); run(listOf(7), true, listOf(1, 2)); run(listOf(9), false, listOf(1, 2)); println(\"done\") }}"
    );
    for rooted in [false, true] {
        let unit = analyze(rooted, &executable);
        let (program, entry) = unit
            .lower_entry(unit.declaration("entry", SymbolKind::Function))
            .unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module
            .functions
            .iter()
            .find(|fun| {
                fun.instructions
                    .iter()
                    .filter(|inst| {
                        matches!(&inst.operation,
                Operation::ClosureConstruct { captures, .. } if captures.len() == 2)
                    })
                    .count()
                    == 2
            })
            .expect("original run function with two actual outer formations");
        assert_exclusive_owner_and_cleanup(run);
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0, 1, 2, 3, 4, 5]),
            b"wrapper-f\nseven\nthin-g\nthin-f\nwrapper-g\nnine\nwrapper-f\nseven\nthin-g\nthin-f\nwrapper-g\nnine\ndone\n",
        );
    }
}

// Check the same physical roles for the byte-identical legacy oracle and the
// source-derived native variant, without borrowing the declaration proof.
fn assert_exclusive_owner_and_cleanup(run: &crate::ssa::model::Function) {
    use crate::ssa::model::{ClosureCaptureOperand::Owned, EntityId, PlaceAccess, TerminatorKind};
    let actual_sites: Vec<_> = run
        .instructions
        .iter()
        .filter(|inst| {
            matches!(&inst.operation,
        Operation::ClosureConstruct { captures, .. } if captures.len() == 2)
        })
        .collect();
    let canonical = |id: EntityId| {
        let mut visits = Vec::new();
        let mut pending = vec![id];
        let mut roots = Vec::new();
        while let Some(value) = pending.pop() {
            if visits.contains(&value) {
                continue;
            }
            visits.push(value);
            let mut incoming = Vec::new();
            for target in run.blocks.iter().skip(1) {
                let Some(index) = target.parameters.iter().position(|id| *id == value) else {
                    continue;
                };
                for predecessor in &run.blocks {
                    let term = &predecessor.terminator.as_ref().unwrap().kind;
                    let edges: &[_] = match term {
                        TerminatorKind::Branch(edge) => &[edge],
                        TerminatorKind::Conditional {
                            when_true,
                            when_false,
                            ..
                        } => &[when_true, when_false],
                        _ => &[],
                    };
                    incoming.extend(
                        edges
                            .iter()
                            .filter(|edge| edge.target == target.id)
                            .map(|edge| edge.arguments[index]),
                    );
                }
                assert!(
                    !incoming.is_empty(),
                    "actual parameter is reached by a real edge"
                );
            }
            if incoming.is_empty() {
                roots.push(value);
            } else {
                pending.extend(incoming);
            }
        }
        match roots.as_slice() {
            [actual] => Some(*actual),
            _ => None,
        }
    };
    let form = |id: EntityId| {
        let bound = canonical(id).unwrap_or_else(|| panic!("one actual root for {id:?}"));
        run.instructions
            .iter()
            .find(|inst| inst.results.contains(&bound))
            .unwrap_or_else(|| panic!("actual instruction for {id:?} -> {bound:?}"))
    };
    let mut bases = Vec::new();
    let mut selected_slots = Vec::new();
    let mut arm_sites = [None; 2];
    let [xs, flag, _flags] = run.blocks[0].parameters.as_slice() else {
        panic!("original own xs, original flag, and original provider");
    };
    let resolve_flag = |value| {
        let mut current = EntityId::Value(value);
        let mut visited = std::collections::BTreeSet::new();
        while visited.insert(current) {
            let root = canonical(current)?;
            if root == *flag {
                return Some(root);
            }
            let producer = run
                .instructions
                .iter()
                .find(|inst| inst.results.contains(&root))?;
            current = match producer.operation {
                Operation::Copy { source } => EntityId::Value(source),
                // Default borrowed scalar parameters are read through their
                // actual entry loan; do not infer a flag from its debug span.
                Operation::Read {
                    source: PlaceAccess::Loan(loan),
                } => EntityId::Loan(loan),
                _ => return None,
            };
        }
        None
    };
    let [true_entry, false_entry] = run
        .blocks
        .iter()
        .filter_map(|block| {
            let TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } = &block.terminator.as_ref()?.kind
            else {
                return None;
            };
            (resolve_flag(*condition) == Some(*flag))
                .then_some([when_true.target, when_false.target])
        })
        .collect::<Vec<_>>()
        .into_iter()
        .reduce(|_, _| panic!("exactly one true original selector"))
        .expect("one real flag dispatch");
    for outer in actual_sites {
        let [EntityId::Value(outer_id)] = outer.results.as_slice() else {
            panic!("one concrete outer environment")
        };
        let Operation::ClosureConstruct { captures, .. } = &outer.operation else {
            unreachable!()
        };
        let [Owned(f), Owned(g)] = captures.as_slice() else {
            panic!("two ordered moved fields")
        };
        let fields = [*f, *g];
        let is_thin = |value| {
            matches!(
                form(EntityId::Value(value)).operation,
                Operation::FunctionAddress { .. }
            )
        };
        let side = match fields.map(is_thin) {
            [false, true] => 0,
            [true, false] => 1,
            _ => panic!("one wrapper and the other original thin pointer"),
        };
        selected_slots.push(side);
        let wrapper = form(EntityId::Value(fields[side]));
        let Operation::ClosureConstruct { captures, .. } = &wrapper.operation else {
            panic!("actual moved wrapper")
        };
        let [Owned(base)] = captures.as_slice() else {
            panic!("one selected base owner")
        };
        let base = canonical(EntityId::Value(*base)).unwrap();
        let Operation::ClosureConstruct { captures, .. } = &form(base).operation else {
            panic!("actual initial base closure")
        };
        let [Owned(captured_xs)] = captures.as_slice() else {
            panic!("actual List owner in base")
        };
        assert_eq!(Some(*xs), canonical(EntityId::Value(*captured_xs)));
        assert!(
            run.instructions.iter().all(|inst| {
                if let Operation::Drop { owner } = inst.operation {
                    let root = canonical(EntityId::Value(owner));
                    root != Some(*xs)
                        && root != Some(base)
                        && root != canonical(EntityId::Value(fields[side]))
                } else {
                    true
                }
            }),
            "xs and the contained base/wrapper only retire through the enclosing owner"
        );
        bases.push(base);
        let uses: Vec<_> = run
            .instructions
            .iter()
            .filter_map(|inst| match inst.operation {
                Operation::CallableInvoke { callable, .. }
                    if canonical(EntityId::Value(callable)) == Some(EntityId::Value(*outer_id)) =>
                {
                    Some((inst.block, inst.id.index(), false))
                }
                Operation::Drop { owner }
                    if canonical(EntityId::Value(owner)) == Some(EntityId::Value(*outer_id)) =>
                {
                    Some((inst.block, inst.id.index(), true))
                }
                _ => None,
            })
            .collect();
        let [(called, before, false), (dropped, after, true)] = uses.as_slice() else {
            panic!("one actual invoke and one actual drop of the same selected environment");
        };
        assert_eq!(called, dropped);
        assert!(before < after);
        assert!(
            arm_sites[side]
                .replace([wrapper.block, outer.block, *dropped])
                .is_none()
        );
    }
    selected_slots.sort_unstable();
    assert_eq!(selected_slots, [0, 1]);
    assert_eq!(
        bases[0], bases[1],
        "exclusive lanes each take the same real original base"
    );
    let reachable = |entry| {
        let mut pending = vec![entry];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(block) = pending.pop() {
            if seen.insert(block) {
                pending.extend(
                    run.block(block)
                        .unwrap()
                        .terminator
                        .as_ref()
                        .unwrap()
                        .kind
                        .targets(),
                );
            }
        }
        seen
    };
    let [true_reaches, false_reaches] = [true_entry, false_entry].map(reachable);
    let [Some(left), Some(right)] = arm_sites else {
        panic!("both complete lanes");
    };
    for block in left {
        assert!(true_reaches.contains(&block) && !false_reaches.contains(&block));
    }
    for block in right {
        assert!(false_reaches.contains(&block) && !true_reaches.contains(&block));
    }
}

#[test]
fn exact_alternative_owned_never_exposes_two_live_nested_slots() {
    for rooted in [false, true] {
        let checked = analyze(rooted, SOURCE);
        let (program, entry) = checked
            .lower_entry(checked.declaration("run", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        let run = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        assert_exclusive_owner_and_cleanup(run);
    }
}
