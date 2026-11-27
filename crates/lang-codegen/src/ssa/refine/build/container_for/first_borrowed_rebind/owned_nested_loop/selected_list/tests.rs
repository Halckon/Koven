use super::*;

#[test]
fn exact_444b_refine_verifies_guarded_nested_owner_across_exhaustion() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::SymbolKind;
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
