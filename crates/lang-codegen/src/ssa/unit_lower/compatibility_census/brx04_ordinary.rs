//! Exact ordinary BR-X04 source, real receipt and same-object native regression.
use super::{SymbolKind, observe};
use crate::ssa::{
    model::{
        EntityId, Function, Instruction, InstructionId, LoanKind, Operation, Origin, ScalarConstant,
    },
    unit_lower::orchestrate::lower_unit_from_facts,
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_unit_names},
    ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction, UnitLoanAction,
        UnitLoweringFacts, check_compilation_unit_ownership,
    },
    parser::{Item, VariableKind},
    source::SourceMap,
    type_checking::{
        UnitAggregateProjectionReceiver, UnitExpressionId, UnitItemId, UnitTypeKind,
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};

const SOURCE: &str = r#"class Leaf(val label: String)
class Holder(val nested: Leaf, var target: Int)
fun exercise(): Unit {
    val source = listOf(Holder(Leaf("kept"), 0))
    borrow val live = source[0].nested.label
    println(live)
}
fun main(): Unit { exercise() }
"#;

fn unique(f: &Function, predicate: impl Fn(&Instruction) -> bool) -> &Instruction {
    let [row] = f
        .instructions
        .iter()
        .filter(|row| predicate(row))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact instruction");
    };
    row
}

// Instruction arena ordinal is not execution order. Certify the actual
// block's physical instruction roster and its order.
fn ordered(f: &Function, ids: &[InstructionId]) -> bool {
    let Some(first) = ids.first().and_then(|id| f.instruction(*id)) else {
        return false;
    };
    let Some(block) = f.block(first.block) else {
        return false;
    };
    let mut previous = None;
    for id in ids {
        let Some(row) = f.instruction(*id) else {
            return false;
        };
        let Some(position) = block.instructions.iter().position(|actual| actual == id) else {
            return false;
        };
        if row.block != first.block || previous.is_some_and(|old| old >= position) {
            return false;
        }
        previous = Some(position);
    }
    true
}

#[test]
#[ignore = "exact ordinary route/physical acceptance; explicit targeted gate"]
fn brx04_ordinary_exact_refine() {
    inspect(false);
}

#[cfg(unix)]
#[test]
#[ignore = "same verified ordinary object; explicit native gate"]
fn brx04_ordinary_same_object_native_bounds() {
    inspect(true);
}

fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

fn inspect(native: bool) {
    // Keep the exact same source as the FE private proof, not a substitute.
    let frontend = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-frontend/src/ownership_checking/compilation_unit/dataflow/borrow_binding/indexed_lexical_probe.rs"
    ));
    let marker = "const ORIGINAL: &str = r#\"";
    let (_, original) = frontend
        .split_once(marker)
        .expect("one original FE fixture");
    assert_eq!(original.split_once("\"#;").unwrap().0, SOURCE);
    assert_eq!(SOURCE.len(), 247);
    assert_eq!(SOURCE.matches("source[0]").count(), 1);
    for index in [0u32, 1] {
        let text = SOURCE.replacen("source[0]", &format!("source[{index}]"), 1);
        let element_text = format!("source[{index}]");
        let middle_text = format!("{element_text}.nested");
        let leaf_text = format!("{middle_text}.label");
        for split in [false, true] {
            let mut sources = SourceMap::new();
            let (classes, tail) = text.split_once("fun exercise").unwrap();
            let (worker, entry) = tail.split_once("fun main").unwrap();
            let split_files = [
                ("app/Entry.ko", format!("package app\nfun main{entry}")),
                ("app/Work.ko", format!("package app\nfun exercise{worker}")),
                ("app/Holder.ko", format!("package app\n{classes}")),
            ];
            assert_eq!(
                fingerprint(&text),
                if index == 0 {
                    0xe37b93b8af6a340a
                } else {
                    0x0e9a311b5ce246d7
                }
            );
            assert_eq!(fingerprint(&split_files[0].1), 0x6c34346ce112372e);
            assert_eq!(
                fingerprint(&split_files[1].1),
                if index == 0 {
                    0xb4cf913857b0db50
                } else {
                    0x143873061ba27215
                }
            );
            assert_eq!(fingerprint(&split_files[2].1), 0x7b07538fac10389b);
            let files = if split {
                split_files
                    .iter()
                    .map(|(path, body)| (*path, body.as_str()))
                    .collect::<Vec<_>>()
            } else {
                vec![("main.ko", text.as_str())]
            };
            let mut descriptors = Vec::new();
            for (path, body) in files {
                let sid = sources.add_source(path, body).unwrap();
                descriptors.push(UnitSourceDescriptor::new("root", path, sid));
            }
            let (environment, types) = standard_environments();
            let snapshot = analyze_unit_names(sources, descriptors, environment).unwrap();
            let names = snapshot.validated_names().expect("original names");
            let sources = snapshot.sources();
            let inputs = snapshot.inputs();
            let raw = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
            let complete =
                complete_compilation_unit_types(sources, &inputs, names, &types, &raw).unwrap();
            assert!(complete.is_same_analysis(&raw));
            let typed = raw.validate().expect("original typed source");
            let declarations = names.names().index().declarations();
            let decl = |name| {
                let [row] = declarations
                    .iter()
                    .filter(|row| {
                        row.kind() == SymbolKind::Function
                            && sources.slice(row.name_span()) == Ok(name)
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one source-qualified authored declaration {name}")
                };
                row
            };
            let work = decl("exercise");
            let main = decl("main");
            let [input] = inputs
                .iter()
                .filter(|row| row.source_id() == work.name_span().source_id())
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual work source")
            };
            let ast = input.parsed().ast();
            let work_span = ast.items().get(work.root()).unwrap().span();
            let [marker] = ast
                .items()
                .iter()
                .filter_map(|(_, node)| {
                    let Item::Variable {
                        kind: VariableKind::BorrowVal(marker),
                        ..
                    } = node.payload()
                    else {
                        return None;
                    };
                    (marker.source_id() == work_span.source_id()
                        && marker.start() >= work_span.start()
                        && marker.end() <= work_span.end())
                    .then_some(*marker)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one source-qualified actual BorrowVal marker");
            };
            let ordinary =
                check_compilation_unit_ownership(sources, &inputs, names, &types, &typed)
                    .unwrap()
                    .validate()
                    .expect("ordinary exact FE receipt");
            let facts = ordinary.ownership();
            let proof = facts
                .indexed_lexical_borrow(
                    typed.types(),
                    UnitItemId::new(work.source_unit(), work.root()),
                )
                .expect("ordinary sealed indexed lexical receipt");
            assert_eq!(proof.source(), input.source_id());
            assert_eq!(proof.marker(), marker);
            assert_eq!(proof.index(), index);
            let [catalog] = facts
                .loan_action_observations()
                .iter()
                .filter(|row| row.source() == work.source_unit())
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual work catalog")
            };
            let [end, drop] = proof.actions();
            let point = UnitDropPoint::AfterStatement(proof.output());
            assert!(
                matches!(catalog.action(end),Some(UnitLoanAction::BorrowBindingEnd(row)) if row.binding()==proof.binding() && row.point()==point)
            );
            assert!(
                matches!(catalog.action(drop),Some(UnitLoanAction::Cleanup{point:at,action:UnitIterationCleanupAction::Drop(row)}) if *at==point && row.target()==UnitDropTarget::Named(proof.owner()) && row.value_origin()==proof.owner_origin())
            );
            let [binding] = facts.borrow_results().bindings() else {
                panic!("actual ordinary BorrowBindingFact")
            };
            assert_eq!(binding.binding(), proof.binding());
            assert_eq!(binding.initializer(), proof.initializer());
            assert_eq!(binding.marker_span(), proof.marker());
            let expr = |spelling: &str| {
                let [id] = ast
                    .expressions()
                    .iter()
                    .filter_map(|(id, row)| {
                        (sources.slice(row.span()) == Ok(spelling)
                            && row.span().start() >= work_span.start()
                            && row.span().end() <= work_span.end())
                        .then_some(UnitExpressionId::new(work.source_unit(), id))
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one source-qualified authored expression {spelling}")
                };
                id
            };
            let span = |id: UnitExpressionId| {
                assert_eq!(id.source_unit(), work.source_unit());
                ast.expressions().get(id.expression()).unwrap().span()
            };
            let address_id = expr(&element_text);
            let middle_id = expr(&middle_text);
            let leaf_id = expr(&leaf_text);
            let address = proof.address();
            let [middle, leaf] = proof.fields();
            assert_eq!(address.expression(), address_id);
            assert_eq!(middle.expression(), middle_id);
            assert_eq!(leaf.expression(), leaf_id);
            assert_eq!(proof.initializer(), leaf_id);
            assert_eq!(address.receiver(), expr("source"));
            assert_eq!(
                sources.slice(span(address.index())),
                Ok(if index == 0 { "0" } else { "1" })
            );
            assert_eq!(
                middle.receiver(),
                UnitAggregateProjectionReceiver::Expression(address_id)
            );
            assert_eq!(
                leaf.receiver(),
                UnitAggregateProjectionReceiver::Expression(middle_id)
            );
            let (lowered, routes) = observe(|| {
                lower_unit_from_facts(
                    sources,
                    &inputs,
                    names,
                    typed.types(),
                    facts,
                    None,
                    main.id(),
                )
            });
            let (program, entry) = lowered.expect("exact ordinary default lowering");
            crate::ssa::verify::verify_program(&program).expect("actual verified ordinary SSA");
            crate::llvm::render_verified_program_with_entry(&program, entry)
                .expect("actual verified ordinary LLVM");
            let [f] = program
                .module(entry.module())
                .unwrap()
                .functions
                .iter()
                .filter(|row| row.origin == Origin::Source(work_span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact authored exercise actor")
            };
            let key = (f.name.clone(), work_span.start(), work_span.end());
            let observed = routes
                .iter()
                .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            assert_eq!(observed, ["refine"], "actual ordinary route");
            let field_index = |ty, field| {
                let Some(UnitTypeKind::Nominal {
                    declaration,
                    arguments,
                }) = typed.types().types().get(ty)
                else {
                    panic!("actual nominal field owner")
                };
                assert!(arguments.is_empty());
                let nominal = typed
                    .types()
                    .signatures()
                    .declaration(*declaration)
                    .unwrap()
                    .nominal()
                    .unwrap();
                let [position] = nominal
                    .fields()
                    .iter()
                    .enumerate()
                    .filter_map(|(i, row)| (row.symbol() == field).then_some(i))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual nominal field")
                };
                position
            };
            let middle_index = field_index(address.element_type(), middle.field());
            let leaf_index = field_index(middle.ty(), leaf.field());
            assert_physical(
                f,
                sources,
                index,
                [
                    span(address.index()),
                    span(middle_id),
                    span(leaf_id),
                    span(expr("println(live)")),
                ],
                [middle_index, leaf_index],
            );
            // Authenticate the actual selected entry, not merely a child
            // with equivalent output if exercise itself were launched.
            let [main_input] = inputs
                .iter()
                .filter(|input| input.source_id() == main.name_span().source_id())
                .collect::<Vec<_>>()[..]
            else {
                panic!("one authored main source")
            };
            let main_ast = main_input.parsed().ast();
            let main_span = main_ast.items().get(main.root()).unwrap().span();
            let actual_main = program
                .module(entry.module())
                .unwrap()
                .function(entry)
                .unwrap();
            assert_eq!(actual_main.origin, Origin::Source(main_span));
            assert_ne!(actual_main.id, f.id);
            let main_key = (actual_main.name.clone(), main_span.start(), main_span.end());
            let main_route = routes
                .iter()
                .filter_map(|(&route, rows)| rows.contains(&main_key).then_some(route))
                .collect::<Vec<_>>();
            assert_eq!(main_route, ["refine"], "actual authored entry route");
            let [(call_id, call_span)] = main_ast
                .expressions()
                .iter()
                .filter_map(|(id, node)| {
                    let span = node.span();
                    (span.source_id() == main_span.source_id()
                        && main_span.start() <= span.start()
                        && span.end() <= main_span.end()
                        && sources.slice(span) == Ok("exercise()")
                        && matches!(
                            node.payload(),
                            lang_frontend::parser::Expression::Call { .. }
                        ))
                    .then_some((id, span))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one authored exercise call in main")
            };
            let typed_call = typed
                .types()
                .call(UnitExpressionId::new(main.source_unit(), call_id))
                .unwrap();
            assert_eq!(
                typed_call.target(),
                lang_frontend::type_checking::UnitCallTarget::Declaration(work.id())
            );
            let call = unique(actual_main, |row| {
                matches!(row.operation, Operation::DirectCall { .. })
            });
            assert_eq!(call.origin, Origin::Source(call_span));
            assert!(
                matches!(&call.operation, Operation::DirectCall { callee, receiver: None, arguments } if *callee == f.id && arguments.is_empty())
            );
            let address_span = span(address_id);
            assert_eq!(sources.slice(address_span), Ok(element_text.as_str()));
            let actual_place = unique(f, |row| {
                matches!(row.operation, Operation::ContainerElementPlace { .. })
            });
            assert_eq!(actual_place.origin, Origin::Source(address_span));
            if native {
                #[cfg(unix)]
                assert_native_bounds(&program, entry, sources, address_span, index);
                #[cfg(not(unix))]
                unreachable!("native signal gate requires Unix");
            } else {
                println!("BR-X04 verified ordinary physical chain (no native bounds execution)");
            }
        }
    }
}
// Run the retained c1c6 physical source-tape oracle only after real ordinary
// emission, whole-program verifier and LLVM success with a Refine route.
fn assert_physical(
    f: &Function,
    sources: &SourceMap,
    index: u32,
    [index_span, middle_span, leaf_span, print_span]: [lang_frontend::source::Span; 4],
    [middle_index, leaf_index]: [usize; 2],
) {
    let list = unique(f, |row| {
        matches!(row.operation, Operation::ContainerConstruct { .. })
            && sources.slice(row.origin.span()) == Ok("listOf(Holder(Leaf(\"kept\"), 0))")
    });
    let list_id = list.id;
    let [EntityId::Value(list)] = list.results.as_slice() else {
        panic!("actual List Value")
    };
    let constant = unique(f, |row| {
        row.origin == Origin::Source(index_span)
            && row.operation == Operation::Constant(ScalarConstant::Integer(i128::from(index)))
    });
    let [EntityId::Value(index_value)] = constant.results.as_slice() else {
        panic!("actual Int index")
    };
    let place = unique(f, |row| {
        matches!(row.operation, Operation::ContainerElementPlace { .. })
    });
    assert_eq!(
        place.operation,
        Operation::ContainerElementPlace {
            owner: EntityId::Value(*list),
            index: *index_value
        }
    );
    let [EntityId::Place(element_place)] = place.results.as_slice() else {
        panic!("checked place")
    };
    let begin = unique(f, |row| {
        row.operation
            == (Operation::BorrowBegin {
                place: *element_place,
                kind: LoanKind::Shared,
            })
    });
    let [EntityId::Loan(element_loan)] = begin.results.as_slice() else {
        panic!("element loan")
    };
    let mid = unique(f, |row| {
        row.operation
            == (Operation::SharedHeapFieldLoan {
                base: *element_loan,
                field: middle_index,
            })
    });
    assert_eq!(mid.origin, Origin::Source(middle_span));
    let [EntityId::Loan(mid_loan)] = mid.results.as_slice() else {
        panic!("nested loan")
    };
    let leaf = unique(f, |row| {
        row.operation
            == (Operation::SharedHeapFieldLoan {
                base: *mid_loan,
                field: leaf_index,
            })
    });
    assert_eq!(leaf.origin, Origin::Source(leaf_span));
    let [EntityId::Loan(leaf_loan)] = leaf.results.as_slice() else {
        panic!("String loan")
    };
    let print = unique(f, |row| {
        matches!(
            row.operation,
            Operation::PrintString { .. } | Operation::PrintLiteral { .. }
        )
    });
    let Operation::PrintString { value: print_loan } = print.operation else {
        panic!("actual borrowed String print")
    };
    assert_eq!(print.origin, Origin::Source(print_span));
    let mut tape = vec![list_id, constant.id, place.id, begin.id, mid.id, leaf.id];
    if print_loan != *leaf_loan {
        let child = unique(f, |row| {
            row.results.as_slice() == [EntityId::Loan(print_loan)]
        });
        assert_eq!(
            child.operation,
            Operation::SharedReborrow { source: *leaf_loan }
        );
        tape.push(child.id);
    }
    tape.push(print.id);
    let end = |loan| unique(f, |row| row.operation == Operation::BorrowEnd { loan });
    if print_loan != *leaf_loan {
        tape.push(end(print_loan).id);
    }
    for loan in [*leaf_loan, *mid_loan, *element_loan] {
        tape.push(end(loan).id);
    }
    let drop = unique(f, |row| row.operation == Operation::Drop { owner: *list });
    tape.push(drop.id);
    assert!(
        ordered(f, &tape),
        "the actual nested loan chain must end child first, before root Drop"
    );
    let mut wrong = f.clone();
    let n = tape.len();
    let mid_end = tape[n - 3];
    let element_end = tape[n - 2];
    let block = f.instruction(mid_end).unwrap().block;
    let roster = &mut wrong.blocks[block.index()].instructions;
    let a = roster.iter().position(|id| *id == mid_end).unwrap();
    let b = roster.iter().position(|id| *id == element_end).unwrap();
    roster.swap(a, b);
    assert!(
        !ordered(&wrong, &tape),
        "mutating actual execution order cannot satisfy original source tape"
    );
}

// This separate ignored gate runs the exact already-verified Program/entry and
// SourceMap. Neither the source nor the compiler entry is recreated for native.
#[cfg(unix)]
fn assert_native_bounds(
    program: &crate::ssa::model::Program,
    entry: crate::ssa::model::FunctionId,
    sources: &SourceMap,
    address_span: lang_frontend::source::Span,
    index: u32,
) {
    use crate::{
        native_tests::TestDirectory,
        test_support::{self, diagnostics},
    };
    use std::{os::unix::process::ExitStatusExt, process::Command, time::Duration};
    let directory = TestDirectory::create();
    let object = directory.join("brx04.o");
    let executable = directory.join("brx04");
    diagnostics::expect(
        crate::llvm::emit_verified_object(program, sources, entry, &object),
        "same authenticated ordinary object emits",
    );
    test_support::assert_native_object(&std::fs::read(&object).expect("read exact emitted object"));
    let mut link = Command::new(test_support::clang());
    link.arg(&object)
        .arg("-o")
        .arg(&executable)
        .current_dir(directory.join("."));
    if cfg!(target_os = "linux") {
        link.arg("-lm");
    }
    let linked = test_support::output_within(
        &mut link,
        Duration::from_secs(30),
        "BR-X04 ordinary object link",
    );
    diagnostics::assert_diagnostic!(
        linked.status.success(),
        "actual ordinary object link failed: {linked:?}"
    );
    let mut run = Command::new(&executable);
    run.current_dir(directory.join("."));
    let output = test_support::output_within(
        &mut run,
        Duration::from_secs(30),
        "BR-X04 ordinary bounds process",
    );
    let source = sources.source_name(address_span.source_id()).unwrap();
    let position = sources
        .position(address_span.source_id(), address_span.start())
        .unwrap();
    match index {
        0 => diagnostics::assert_diagnostic!(
            output.status.code() == Some(0)
                && output.stdout == b"kept\n"
                && output.stderr.is_empty(),
            "ordinary valid address native output mismatch: {output:?}"
        ),
        1 => {
            let expected = format!(
                "abort: index 1 out of bounds for size 1\n  at {source}:{}:{}\n",
                position.line(),
                position.column()
            );
            diagnostics::assert_diagnostic!(
                output.status.signal() == Some(6)
                    && output.stdout.is_empty()
                    && output.stderr == expected.as_bytes(),
                "ordinary invalid address must SIGABRT at the exact authored element, expected={expected:?}: {output:?}"
            );
        }
        _ => panic!("exact frozen index control"),
    }
    println!(
        "BR-X04 ordinary native exact index={index} source={source}:{}:{} status={:?} stdout={} stderr={}",
        position.line(),
        position.column(),
        output.status,
        output.stdout.len(),
        output.stderr.len()
    );
}
