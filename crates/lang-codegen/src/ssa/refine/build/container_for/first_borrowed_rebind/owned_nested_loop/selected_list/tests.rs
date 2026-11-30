use super::*;

const SOURCE: &str = r#"fun read(xs: List<Int>) {}
fun run(flags: List<Boolean>) {
            var f: move () -> Unit = move {}
            for (flag in flags) {
                var xs = listOf(0)
                if (flag) { xs = listOf(1) } else { xs = listOf(2) }
                val g: move () -> Unit = move { read(xs) }
                val next: move () -> Unit = move { val used = g() }
                f = next
            }
            val used = f()
        }"#;

#[test]
fn exact_444b_refine_verifies_guarded_nested_owner_across_exhaustion() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::SymbolKind;
    assert_eq!(SOURCE.len(), 444);
    let extra_terminal = SOURCE.replace(
        "            val used = f()
        }",
        "            val used = f()
            val again = f()
        }",
    );
    assert_ne!(extra_terminal, SOURCE);
    let near = SOURCE.replace("{ xs = listOf(1) }", "{ val extra = 1; xs = listOf(1) }");
    let mut failures = Vec::new();
    for rooted in [false, true] {
        let analyze = |src| {
            if rooted {
                UnitSource::analyze_rooted("444b-refine.ko", src)
            } else {
                UnitSource::analyze("444b-refine.ko", src)
            }
        };
        for (is_near, source) in [
            (true, near.as_str()),
            (true, extra_terminal.as_str()),
            (false, SOURCE),
        ] {
            let unit = analyze(source).expect("real strict FE");
            unit.assert_frontend_clean();
            let run = unit.declaration("run", SymbolKind::Function);
            let result = unit.lower_entry(run);
            if is_near {
                assert!(
                    result.is_err(),
                    "extra arm or additional terminal call unexpectedly lowered"
                );
                continue;
            }
            match result {
                Err(error) => failures.push(format!(
                    "rooted={rooted}: {error:?}, source={:?}",
                    error.span.map(|span| unit.sources().slice(span))
                )),
                Ok((program, run)) => {
                    crate::ssa::verify::verify_program(&program).unwrap();
                    let llvm = crate::llvm::render_verified_program(&program).unwrap();
                    assert!(!llvm.is_empty());
                    let function = program.module(run.module()).unwrap().function(run).unwrap();
                    let selected_splits = function
                        .blocks
                        .iter()
                        .filter(|block| {
                            block.terminator.as_ref().is_some_and(|term| {
                                matches!(
                                    term.kind,
                                    crate::ssa::model::TerminatorKind::Conditional { .. }
                                ) && unit.sources().slice(term.origin.span())
                                    == Ok("if (flag) { xs = listOf(1) } else { xs = listOf(2) }")
                            })
                        })
                        .count();
                    use crate::ssa::model::{EntityId, Operation, SsaTypeKind, TerminatorKind};
                    let module = program.module(run.module()).unwrap();
                    let forms = function
                        .instructions
                        .iter()
                        .filter_map(|i| {
                            let Operation::ClosureConstruct { captures, .. } = &i.operation else {
                                return None;
                            };
                            let [crate::ssa::model::ClosureCaptureOperand::Owned(g)] =
                                captures.as_slice()
                            else {
                                return None;
                            };
                            let EntityType::Value(ty) = function.entity(EntityId::Value(*g))?.ty
                            else {
                                return None;
                            };
                            if !matches!(
                                module.type_kind(ty),
                                Some(SsaTypeKind::ConcreteClosure { .. })
                            ) {
                                return None;
                            }
                            let [owner @ EntityId::Value(_)] = i.results.as_slice() else {
                                return None;
                            };
                            let TerminatorKind::Branch(edge) =
                                &function.block(i.block)?.terminator.as_ref()?.kind
                            else {
                                return None;
                            };
                            Some((*owner, EntityId::Value(*g), edge))
                        })
                        .collect::<Vec<_>>();
                    let [(a, ga, first), (b, gb, back)] = forms.as_slice() else {
                        panic!("two physical f formations and carrying edges");
                    };
                    assert_ne!(a, b);
                    assert_ne!(ga, gb);
                    assert_eq!(first.target, back.target);
                    let column = first
                        .arguments
                        .iter()
                        .position(|value| value == a)
                        .expect("first physical f carries");
                    assert_eq!(
                        back.arguments[column], *b,
                        "fresh physical f on steady backedge"
                    );
                    assert!(!first.arguments.contains(ga) && !back.arguments.contains(gb));
                    let header = function.block(first.target).unwrap();
                    let TerminatorKind::Conditional { condition, .. } =
                        header.terminator.as_ref().unwrap().kind
                    else {
                        panic!("steady provider guard");
                    };
                    let guard = function
                        .instructions
                        .iter()
                        .find(|i| i.results == [EntityId::Value(condition)])
                        .unwrap();
                    let Operation::Compare { left: cursor, .. } = guard.operation else {
                        panic!("real cursor comparison");
                    };
                    let col = header
                        .parameters
                        .iter()
                        .position(|data| *data == EntityId::Value(cursor))
                        .unwrap();
                    let updates = [first.arguments[col], back.arguments[col]];
                    assert_ne!(updates[0], updates[1]);
                    for update in updates {
                        assert!(function.instructions.iter().any(|i| i.results == [update]
                            && matches!(
                                i.operation,
                                Operation::Binary {
                                    operator: BinaryOperator::Add,
                                    ..
                                }
                            )));
                    }
                    assert_eq!(
                        selected_splits, 2,
                        "first and steady contain their real selected-list split"
                    );
                    eprintln!(
                        "444B verified full source rooted={rooted}, selected_splits={selected_splits}"
                    );
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn exact_444b_formation_choice_survives_later_selector_evaluation() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use crate::ssa::model::{
        ClosureCaptureOperand, Definition, EntityId, LoanKind, Operation, PlaceAccess,
        ScalarConstant, TerminatorKind,
    };
    use lang_frontend::name_resolution::SymbolKind;
    assert_eq!(
        SOURCE.len(),
        444,
        "use the original legacy source without a fixture variant"
    );
    for unit in [
        UnitSource::analyze("444b-choice.ko", SOURCE),
        UnitSource::analyze_rooted("444b-choice.ko", SOURCE),
    ] {
        let unit = unit.expect("exact original through strict ownership");
        unit.assert_frontend_clean();
        let (program, run) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("ordinary verified SSA");
        crate::ssa::verify::verify_program(&program).unwrap();
        let function = program.module(run.module()).unwrap().function(run).unwrap();
        let one = |i: &crate::ssa::model::Instruction| {
            let [EntityId::Value(v)] = i.results.as_slice() else {
                panic!("unique value");
            };
            *v
        };
        let defining = |value| {
            let Definition::InstructionResult { instruction, .. } =
                function.entity(value)?.definition
            else {
                return None;
            };
            function.instruction(instruction)
        };
        let label =
            |i: &crate::ssa::model::Instruction| unit.sources().slice(i.origin.span()).unwrap();

        let mut checkpoints = Vec::new();
        let mut selector_reads = Vec::new();
        for split in &function.blocks {
            let term = split.terminator.as_ref().unwrap();
            if unit.sources().slice(term.origin.span())
                != Ok("if (flag) { xs = listOf(1) } else { xs = listOf(2) }")
            {
                continue;
            }
            let TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } = &term.kind
            else {
                continue; // Arm continuations can share the source origin.
            };
            let selector = defining(EntityId::Value(*condition)).expect("actual selector read");
            assert_eq!(selector.block, split.id);
            let Operation::Read {
                source: PlaceAccess::Loan(flag),
            } = selector.operation
            else {
                panic!("original flag must be read from its loan");
            };
            let flag_begin = defining(EntityId::Loan(flag)).expect("actual live element loan");
            let Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } = flag_begin.operation
            else {
                panic!("fresh provider element");
            };
            assert!(matches!(
                defining(EntityId::Place(place)).unwrap().operation,
                Operation::ContainerElementPlace {
                    owner: EntityId::Loan(_),
                    ..
                }
            ));
            selector_reads.push(selector.id);
            let arm = |edge: &crate::ssa::model::Edge, literal| {
                let b = function.block(edge.target).unwrap();
                let ctor = b
                    .instructions
                    .iter()
                    .map(|id| function.instruction(*id).unwrap())
                    .find(|i| matches!(i.operation, Operation::ContainerConstruct { .. }))
                    .expect("actual qualified arm List allocation");
                let Operation::ContainerConstruct { elements, .. } = &ctor.operation else {
                    unreachable!();
                };
                let [item] = elements.as_slice() else {
                    panic!("one actual List element");
                };
                let item = defining(EntityId::Value(*item)).unwrap();
                assert!(
                    matches!(item.operation, Operation::Constant(ScalarConstant::Integer(n)) if n == literal)
                );
                let TerminatorKind::Branch(outgoing) = &b.terminator.as_ref().unwrap().kind else {
                    panic!("actual arm continuation");
                };
                let created = EntityId::Value(one(ctor));
                let column = outgoing
                    .arguments
                    .iter()
                    .position(|arg| *arg == created)
                    .expect("the actual created List on the incoming selection edge");
                (created, outgoing.target, column)
            };
            let [t, f] = [arm(when_true, 1), arm(when_false, 2)];
            assert_ne!(t.0, f.0);
            assert_eq!(
                (t.1, t.2),
                (f.1, f.2),
                "both distinct allocations reach one owned column"
            );
            let joined = function.block(t.1).unwrap();
            let EntityId::Value(xs) = joined.parameters[t.2] else {
                panic!("selected owner");
            };
            let g = joined
                .instructions
                .iter()
                .map(|id| function.instruction(*id).unwrap())
                .find(|i| {
                    label(i) == "move { read(xs) }"
                        && matches!(&i.operation,
                    Operation::ClosureConstruct { captures, .. }
                    if captures == &[ClosureCaptureOperand::Owned(xs)])
                })
                .expect("actual selected owner moved into the one physical g field");
            let root = joined
                .instructions
                .iter()
                .map(|id| function.instruction(*id).unwrap())
                .find(|i| {
                    label(i) == "move { val used = g() }"
                        && matches!(&i.operation,
                    Operation::ClosureConstruct { captures, .. }
                    if captures == &[ClosureCaptureOperand::Owned(one(g))])
                })
                .expect("g itself moved into the sole f capture; selector is not stored");
            let TerminatorKind::Branch(outgoing) = &joined.terminator.as_ref().unwrap().kind else {
                panic!("real first or steady edge to the common header");
            };
            checkpoints.push((xs, one(g), one(root), outgoing));
        }
        let [
            (first_xs, first_g, first, entry),
            (steady_xs, steady_g, steady, back),
        ] = checkpoints.as_slice()
        else {
            panic!("independent first and steady selection");
        };
        assert_ne!(first_xs, steady_xs);
        assert_ne!(first_g, steady_g);
        assert_ne!(first, steady);
        assert_eq!(entry.target, back.target);
        let p = entry
            .arguments
            .iter()
            .position(|e| *e == EntityId::Value(*first))
            .unwrap();
        assert_eq!(back.arguments[p], EntityId::Value(*steady));
        let header = function.block(entry.target).unwrap();
        let carried = header.parameters[p];
        let TerminatorKind::Conditional {
            when_false: exhausted,
            ..
        } = &header.terminator.as_ref().unwrap().kind
        else {
            panic!("real steady provider guard");
        };
        let mut incoming = exhausted;
        let mut current = carried;
        let mut visited = std::collections::BTreeSet::new();
        loop {
            assert!(
                visited.insert(incoming.target),
                "terminal path cannot reenter selection"
            );
            let b = function.block(incoming.target).unwrap();
            if let Some(column) = incoming.arguments.iter().position(|arg| *arg == current) {
                current = b.parameters[column];
            }
            let EntityId::Value(terminal_owner): EntityId = current else {
                panic!("terminal owner");
            };
            let mut invoked = false;
            for id in &b.instructions {
                let i = function.instruction(*id).unwrap();
                assert!(
                    !matches!(i.operation, Operation::Read { .. }),
                    "no terminal selector reread"
                );
                if matches!(i.operation, Operation::CallableInvoke { callable, .. } if callable == terminal_owner)
                {
                    assert!(!invoked, "invoke the selected root once");
                    invoked = true;
                }
                if matches!(i.operation, Operation::Drop { owner } if owner == terminal_owner) {
                    assert!(invoked, "retire exactly the root already invoked");
                }
            }
            if invoked {
                assert_eq!(
                    b.instructions
                        .iter()
                        .filter(|id| matches!(function.instruction(**id).unwrap().operation,
                        Operation::Drop { owner } if owner == terminal_owner))
                        .count(),
                    1
                );
                break;
            }
            assert!(
                b.instructions.is_empty(),
                "only forward over an empty continuation"
            );
            let TerminatorKind::Branch(next) = &b.terminator.as_ref().unwrap().kind else {
                panic!("terminal continuation");
            };
            incoming = next;
        }
        assert_eq!(selector_reads.len(), 2);
        assert_ne!(
            selector_reads[0], selector_reads[1],
            "later flag evaluation has a distinct SSA identity"
        );
    }
}
