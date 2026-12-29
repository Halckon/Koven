//! SPEC-0330: ordinary-source downstream observations; no native/object execution.
use super::{integer_range_value_tests::collect_sources, verify::verify_program};
use crate::test_support::diagnostics::{diagnostic, expect};

#[test]
fn while_refined_enum_and_nullable_sources_reach_verified_llvm() {
    let sources = [
        // Each successful condition is made false before the normal backedge.
        r#"enum class Shape { A(value: Int), B }
class Guard { deinit() { println("normal-drop") } }
fun entry(): Unit {
    var current: Shape = Shape.A(41)
    var total: Int = 0
    while (current is Shape.A) {
        val guard = Guard()
        val seen: Int = current.value
        total = total + seen
        current = Shape.B
    }
    if (total == 41) { println("enum-normal") } else { println("bad-value") }
}"#,
        r#"class Holder(val value: Int)
class Guard { deinit() { println("continue-drop") } }
fun entry(): Unit {
    var current: Holder? = Holder(42)
    var total: Int = 0
    while (current != null) {
        val guard = Guard()
        val seen: Int = current.value
        total = total + seen
        current = null
        continue
    }
    if (total == 42) { println("nullable-continue") } else { println("bad-value") }
}"#,
        // The first iteration unconditionally exits; outer owner remains after the loop.
        r#"enum class Shape { A(value: Int), B }
class Guard(val label: String) { deinit() { println(this.label) } }
fun entry(): Unit {
    val outer = Guard("outer-drop")
    var current: Shape = Shape.A(43)
    while (current is Shape.A) {
        val inner = Guard("break-drop")
        val seen: Int = current.value
        if (seen == 43) { println("enum-break") } else { println("bad-value") }
        break
    }
    println("after-break")
}"#,
        r#"class Holder(val value: Int)
class Guard(val label: String) { deinit() { println(this.label) } }
fun work(own initial: Holder?): Unit {
    val outer = Guard("outer-drop")
    var current: Holder? = initial
    while (current != null) {
        val inner = Guard("return-drop")
        val seen: Int = current.value
        if (seen == 44) { println("nullable-return") } else { println("bad-value") }
        return
    }
    println("zero-iteration")
}
fun entry(): Unit {
    val initial: Holder? = Holder(44)
    work(initial)
    println("after-return")
}"#,
    ]
    .map(str::to_owned);
    let observations = collect_sources(&sources);
    assert_eq!(observations.len(), 8);
    let outcomes = observations
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            let result = result.and_then(|program| {
                verify_program(&program).map_err(|error| format!("SSA verify: {error:?}"))?;
                let llvm = crate::llvm::render_verified_program(&program)
                    .map_err(|error| format!("LLVM: {error:?}"))?;
                diagnostic!(
                    "WHILE LLVM case={} unit={} {llvm}",
                    index / 2,
                    index % 2 == 1
                );
                Ok(())
            });
            diagnostic!(
                "WHILE OUTCOME case={} unit={} {result:?}",
                index / 2,
                index % 2 == 1
            );
            result
        })
        .collect::<Vec<_>>();
    // Every ordinary-source phase outcome has been retained before any oracle.
    for result in outcomes {
        expect(result, "refined while body reaches verified SSA and LLVM");
    }
}

/// Assert the original public N02 fixture lowers at the sealed Unit boundary.
/// Native behavior and actual Project route are separate evidence.
#[test]
fn original_borrowed_enum_loop_reports_actual_unit_boundary() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::SymbolKind;

    const CLI_CASE: &str = include_str!("../../../lang-cli/tests/project_cli/enum_case_borrow.rs");
    let fixture = CLI_CASE
        .split_once("fn borrowed_active_enum_payload_survives_while_jumps_and_post_loop_read() {")
        .expect("the original public fixture")
        .1;
    let authored = |declaration: &str| {
        fixture
            .split_once(declaration)
            .expect("the original fixture fragment")
            .1
            .split_once("\"#;")
            .expect("the complete original fragment")
            .0
    };
    let types = authored("const TYPES: &str = r#\"");
    let visitor = authored("const VISITOR: &str = r#\"");
    let main = authored("const MAIN: &str = r#\"");
    let text = format!("{types}\n{visitor}\n{main}");
    for rooted in [false, true] {
        // Built-in println, literals and interpolation use the normal standard
        // environments in UnitSource; the fixture has no imported standard source.
        let admitted = if rooted {
            UnitSource::analyze_rooted("borrowed-enum-loop.ko", &text)
        } else {
            UnitSource::analyze("borrowed-enum-loop.ko", &text)
        };
        let unit = admitted
            .unwrap_or_else(|error| panic!("rooted={rooted}: strict frontend admission={error:?}"));
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(text.as_str())
        );
        eprintln!(
            "rooted={rooted}: strict frontend clean; actual loans={:?}; drops={:?}",
            unit.ownership().loans(),
            unit.ownership().drops()
        );
        // Inspect remains the same authored function, selected independently as
        // a Unit root to distinguish its body from the caller and its ownership.
        for name in ["main", "inspect"] {
            let declaration = unit.declaration(name, SymbolKind::Function);
            let item = unit.declaration_span(declaration);
            let (program, _) = unit.lower_entry(declaration).unwrap_or_else(|error| {
                panic!(
                    "rooted={rooted} entry={name} item={item:?}: Unit lowering={error:?}; source slice={:?}",
                    error.span.map(|span| unit.sources().slice(span))
                )
            });
            verify_program(&program).unwrap_or_else(|error| {
                panic!("rooted={rooted} entry={name} item={item:?}: SSA verify={error:?}")
            });
        }
    }
}

mod owned_enum_active_rematch;

mod owned_enum_delegated_rematch;

#[test]
fn observe_nullable_storage_and_while_boundaries() {
    let sources = [
        r#"class Holder(val value: Int)
fun entry(): Unit {
    var current: Holder? = Holder(42)
}"#,
        r#"class Holder(val value: Int)
fun entry(own initial: Holder?): Unit {
    var current: Holder? = initial
    current = null
}"#,
        r#"class Holder(val value: Int)
fun entry(own initial: Holder?): Unit {
    var current: Holder? = initial
    while (current != null) { current = null }
}"#,
        r#"class Holder(val value: Int)
fun entry(own initial: Holder?): Unit {
    var current: Holder? = initial
    while (current != null) {
        val seen: Int = current.value
        if (seen == 42) { println("seen") }
        return
    }
}"#,
    ]
    .map(str::to_owned);
    let observations = collect_sources(&sources);
    assert_eq!(observations.len(), 8);
    for (index, result) in observations.iter().enumerate() {
        diagnostic!(
            "NULLABLE BOUNDARY case={} unit={} stage={}",
            index / 2,
            index % 2 == 1,
            match result {
                Ok(_) => "verified SSA",
                Err(error) => error.as_str(),
            }
        );
    }
    // This exact records actual phase boundaries; success means observation only.
}

#[test]
fn enum_type_tests_preserve_last_use_cleanup_for_owned_roots() {
    let sources = ["subject is Shape.A", "subject !is Shape.A", "(subject) is Shape.A", "(subject) !is Shape.A"]
        .map(|condition| format!(
            "enum class Shape {{ A(value: String), B }}\nfun entry(own subject: Shape): Boolean = {condition}"
        ));
    let observations = collect_sources(&sources);
    assert_eq!(observations.len(), 8);
    let outcomes = observations
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            let result = result.and_then(|program| {
                verify_program(&program).map_err(|error| format!("SSA verify: {error:?}"))?;
                verify_last_enum_read_precedes_drop(&program)?;
                let llvm = crate::llvm::render_verified_program(&program)
                    .map_err(|error| format!("LLVM: {error:?}"))?;
                diagnostic!("ENUM LAST USE LLVM case={index} {llvm}");
                Ok(())
            });
            diagnostic!("ENUM LAST USE OUTCOME case={index} {result:?}");
            result
        })
        .collect::<Vec<_>>();
    for result in outcomes {
        expect(
            result,
            "ordinary enum test reads tag before final owner cleanup",
        );
    }
}

#[test]
fn direct_nullable_construction_storage_preserves_reachable_demand() {
    let sources = [
        r#"class Holder(val value: Int)
fun entry(): Unit {
    val current: Holder? = Holder(42)
    if (current == null) { println("bad") } else { println("present") }
}"#,
        r#"class Holder(val value: Int)
fun entry(): Unit {
    println("done")
    return
    val unused: Holder? = Holder(42)
}"#,
        r#"class Holder(val value: Int)
fun entry(own current: Holder?): Unit {
    if (current == null) { println("absent") } else { println("present") }
}"#,
        r#"class Holder(val value: Int)
fun entry(): Unit { val _ = Holder(42) }"#,
    ]
    .map(str::to_owned);
    let observations = collect_sources(&sources);
    assert_eq!(observations.len(), 8);
    let outcomes = observations
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            let result = result.and_then(|program| {
                verify_program(&program).map_err(|error| format!("SSA verify: {error:?}"))?;
                let llvm = crate::llvm::render_verified_program(&program)
                    .map_err(|error| format!("LLVM: {error:?}"))?;
                diagnostic!("LOCAL STORAGE LLVM case={index} {llvm}");
                Ok(())
            });
            diagnostic!("LOCAL STORAGE OUTCOME case={index} {result:?}");
            result
        })
        .collect::<Vec<_>>();
    for (index, result) in outcomes.into_iter().enumerate() {
        if index < 6 {
            expect(
                result,
                "direct nullable storage and reachability controls lower normally",
            );
        } else {
            // The original f85 baseline has the same discard-owner cleanup gap.
            let start = if index == 6 { 53 } else { 63 };
            assert_eq!(
                result,
                Err(format!(
                    "lower: LoweringError {{ kind: MissingFact, span: Some(Span {{ source_id: SourceId(0), start: {start}, end: {} }}) }}",
                    start + 1
                ))
            );
        }
    }
}

fn verify_last_enum_read_precedes_drop(program: &super::model::Program) -> Result<(), String> {
    use super::model::Operation;
    let tests = program
        .modules
        .iter()
        .flat_map(|module| &module.functions)
        .flat_map(|function| {
            function.instructions.iter().filter_map(move |instruction| {
                match instruction.operation {
                    Operation::TaggedDiscriminant { owner } => Some((function, instruction, owner)),
                    _ => None,
                }
            })
        })
        .collect::<Vec<_>>();
    if tests.len() != 1 {
        return Err(format!("expected one actual tag read, got {}", tests.len()));
    }
    let (function, tag, owner) = tests[0];
    let drops = function.instructions.iter().filter(|instruction|
        matches!(instruction.operation, Operation::Drop { owner: dropped } if dropped == owner)
    ).collect::<Vec<_>>();
    if drops.len() != 1 {
        return Err(format!(
            "expected one drop of tag owner, got {}",
            drops.len()
        ));
    }
    let drop = drops[0];
    if tag.block != drop.block {
        return Err("tag read and final owner drop must share the straight-line block".to_owned());
    }
    let block = function
        .blocks
        .iter()
        .find(|block| block.id == tag.block)
        .ok_or_else(|| "tag block missing".to_owned())?;
    let tag_position = block
        .instructions
        .iter()
        .position(|id| *id == tag.id)
        .ok_or_else(|| "tag instruction absent from block".to_owned())?;
    let drop_position = block
        .instructions
        .iter()
        .position(|id| *id == drop.id)
        .ok_or_else(|| "drop instruction absent from block".to_owned())?;
    if tag_position >= drop_position {
        return Err("owner dropped before discriminator read".to_owned());
    }
    Ok(())
}

#[path = "while_flow_tests/mixed_exit_events.rs"]
mod mixed_exit_events;

#[path = "while_flow_tests/proof_cases.rs"]
pub(in crate::ssa) mod proof_cases;

#[test]
fn bounded_while_fixture_reaches_verified_llvm_before_native() {
    let source =
        include_str!("../../../lang-cli/tests/fixtures/while-flow-0330/success.ko").to_owned();
    let outcomes = collect_sources(&[source])
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            let result = result.and_then(|program| {
                verify_program(&program).map_err(|error| format!("SSA verify: {error:?}"))?;
                crate::llvm::render_verified_program(&program)
                    .map_err(|error| format!("LLVM: {error:?}"))?;
                Ok(())
            });
            diagnostic!("BOUNDED WHILE unit={} {result:?}", index == 1);
            result
        })
        .collect::<Vec<_>>();
    assert_eq!(outcomes.len(), 2);
    for outcome in outcomes {
        expect(outcome, "complete bounded fixture reaches verified LLVM");
    }
}

#[test]
fn bounded_pending_child_fixture_reaches_verified_llvm_before_native() {
    let source =
        include_str!("../../../lang-cli/tests/fixtures/while-flow-0330/pending.ko").to_owned();
    let outcomes = collect_sources(&[source])
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            let result = result.and_then(|program| {
                verify_program(&program).map_err(|error| format!("SSA verify: {error:?}"))?;
                crate::llvm::render_verified_program(&program)
                    .map_err(|error| format!("LLVM: {error:?}"))?;
                Ok(())
            });
            diagnostic!("BOUNDED PENDING unit={} {result:?}", index == 1);
            result
        })
        .collect::<Vec<_>>();
    assert_eq!(outcomes.len(), 2);
    for outcome in outcomes {
        expect(
            outcome,
            "complete bounded pending fixture reaches verified LLVM",
        );
    }
}

#[test]
fn bounded_if_retest_fixture_reaches_verified_llvm_before_native() {
    let source = format!(
        "{}\nfun entry(): Unit = main()\n",
        include_str!("../../../lang-cli/tests/fixtures/while-flow-0330/retest.ko"),
    );
    let outcomes = collect_sources(&[source])
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            let result = result.and_then(|program| {
                verify_program(&program).map_err(|error| format!("SSA verify: {error:?}"))?;
                crate::llvm::render_verified_program(&program)
                    .map_err(|error| format!("LLVM: {error:?}"))?;
                Ok(())
            });
            diagnostic!("BOUNDED IF RETEST unit={} {result:?}", index == 1);
            result
        })
        .collect::<Vec<_>>();
    assert_eq!(outcomes.len(), 2);
    for outcome in outcomes {
        expect(
            outcome,
            "complete bounded if-retest fixture reaches verified LLVM",
        );
    }
}

#[test]
fn bounded_numeric_proof_fixture_reaches_verified_llvm_before_native() {
    let source = format!(
        "{}\nfun entry(): Unit = main()\n",
        include_str!("../../../lang-cli/tests/fixtures/while-flow-0330/numeric.ko"),
    );
    let outcomes = collect_sources(&[source])
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            let result = result.and_then(|program| {
                verify_program(&program).map_err(|error| format!("SSA verify: {error:?}"))?;
                crate::llvm::render_verified_program(&program)
                    .map_err(|error| format!("LLVM: {error:?}"))?;
                Ok(())
            });
            diagnostic!("BOUNDED NUMERIC PROOF unit={} {result:?}", index == 1);
            result
        })
        .collect::<Vec<_>>();
    assert_eq!(outcomes.len(), 2);
    for outcome in outcomes {
        expect(
            outcome,
            "complete bounded numeric proof fixture reaches verified LLVM",
        );
    }
}

#[test]
fn bounded_borrowed_for_fixture_reaches_verified_llvm_before_native() {
    let source = format!(
        "{}\nfun entry(): Unit = main()\n",
        include_str!("../../../lang-cli/tests/fixtures/while-flow-0330/inner-borrowed.ko"),
    );
    let outcomes = collect_sources(&[source])
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            let result = result.and_then(|program| {
                verify_program(&program).map_err(|error| format!("SSA verify: {error:?}"))?;
                crate::llvm::render_verified_program(&program)
                    .map_err(|error| format!("LLVM: {error:?}"))?;
                Ok(())
            });
            diagnostic!("BOUNDED BORROWED FOR unit={} {result:?}", index == 1);
            result
        })
        .collect::<Vec<_>>();
    assert_eq!(outcomes.len(), 2);
    for outcome in outcomes {
        expect(
            outcome,
            "complete bounded borrowed for fixture reaches verified LLVM",
        );
    }
}

#[test]
fn bounded_outer_borrowed_for_fixture_reaches_verified_llvm_before_native() {
    let source = format!(
        "{}\nfun entry(): Unit = main()\n",
        include_str!("../../../lang-cli/tests/fixtures/while-flow-0330/outer-borrowed.ko"),
    );
    let outcomes = collect_sources(&[source])
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            let result = result.and_then(|program| {
                verify_program(&program).map_err(|error| format!("SSA verify: {error:?}"))?;
                crate::llvm::render_verified_program(&program)
                    .map_err(|error| format!("LLVM: {error:?}"))?;
                Ok(())
            });
            diagnostic!("BOUNDED OUTER BORROWED FOR unit={} {result:?}", index == 1);
            result
        })
        .collect::<Vec<_>>();
    assert_eq!(outcomes.len(), 2);
    for outcome in outcomes {
        expect(
            outcome,
            "complete bounded outer borrowed for fixture reaches verified LLVM",
        );
    }
}

pub(in crate::ssa) mod borrow_value_field_tests {
    //! SPEC-0309: inspect only unchanged Programs lowered from ordinary source.
    use super::super::{
        LoweringErrorKind, borrow_memory_test_support::single, borrow_storage_contract_tests::unit,
        model::*, verify::verify_program,
    };
    use crate::native_borrow_value_field_cases::{CLONE, COPYABLE, STRING};

    fn named<'a>(program: &'a Program, name: &str) -> &'a Function {
        program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(name))
            .unwrap()
    }

    fn check(program: Program, copyable: bool) {
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let f = named(&program, "observe");
        let parent = f.block(f.entry_block().unwrap()).unwrap().parameters[0];
        assert!(matches!(
            f.entity(parent).unwrap().ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            }
        ));
        let children = f
            .instructions
            .iter()
            .enumerate()
            .filter_map(|(i, instruction)| {
                if let Operation::SharedFieldLoan { base, field } = instruction.operation {
                    assert_eq!(EntityId::Loan(base), parent);
                    assert_eq!(field, usize::from(!copyable));
                    Some((i, instruction.results[0]))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(
            children.len(),
            2,
            "each repeated access derives its own child"
        );
        for (begin, child) in children {
            let ends = f.instructions.iter().enumerate().filter_map(|(i, instruction)| {
            matches!(instruction.operation, Operation::BorrowEnd { loan } if EntityId::Loan(loan) == child).then_some(i)
        }).collect::<Vec<_>>();
            let [end] = ends.as_slice() else {
                panic!("one end per child")
            };
            assert!(begin < *end);
            assert!(f.instructions[begin + 1..*end].iter().any(|instruction| {
            if copyable {
                matches!(instruction.operation, Operation::Read { source: PlaceAccess::Loan(loan) } if EntityId::Loan(loan) == child)
            } else {
                matches!(instruction.operation, Operation::DirectCall { .. }) && instruction.operation.entities().contains(&child)
            }
        }));
        }
        for instruction in &f.instructions {
            assert!(
                !matches!(instruction.operation, Operation::BorrowEnd { loan } if EntityId::Loan(loan) == parent)
            );
            assert!(
                !matches!(instruction.operation, Operation::Read { source: PlaceAccess::Loan(loan) } if EntityId::Loan(loan) == parent)
            );
            assert!(!matches!(
                instruction.operation,
                Operation::Drop { .. }
                    | Operation::StringClone { .. }
                    | Operation::AggregateProject { .. }
            ));
        }
        let entry = named(&program, "entry");
        let calls = entry
            .instructions
            .iter()
            .enumerate()
            .filter_map(|(index, instruction)| {
                if let Operation::DirectCall {
                    callee, arguments, ..
                } = &instruction.operation
                {
                    Some((
                        index,
                        program.modules[0].function(*callee).unwrap(),
                        arguments,
                    ))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let (_, _, delivered) = calls
            .iter()
            .find(|(_, function, _)| function.name.contains("finish"))
            .unwrap();
        let [EntityId::Value(owner)] = delivered.as_slice() else {
            panic!("whole owner delivery")
        };
        let reads = calls
            .iter()
            .filter(|(_, function, _)| function.name.contains("observe"))
            .collect::<Vec<_>>();
        assert_eq!(reads.len(), 2);
        for (call, _, arguments) in reads {
            let [EntityId::Loan(loan)] = arguments.as_slice() else {
                panic!("caller borrows owner")
            };
            let Definition::InstructionResult { instruction, .. } =
                entry.entity(EntityId::Loan(*loan)).unwrap().definition
            else {
                panic!("caller loan")
            };
            let Operation::BorrowBegin { place, .. } =
                entry.instruction(instruction).unwrap().operation
            else {
                panic!("root loan")
            };
            let Definition::InstructionResult { instruction, .. } =
                entry.entity(EntityId::Place(place)).unwrap().definition
            else {
                panic!("root storage")
            };
            assert!(
                matches!(entry.instruction(instruction).unwrap().operation, Operation::RootPlace { owner: root } if root == *owner)
            );
            let ends = entry.instructions.iter().enumerate().filter_map(|(i, instruction)| matches!(instruction.operation, Operation::BorrowEnd { loan: ended } if ended == *loan).then_some(i)).collect::<Vec<_>>();
            let [end] = ends.as_slice() else {
                panic!("one caller loan end")
            };
            let (delivery, _, _) = calls
                .iter()
                .find(|(_, function, _)| function.name.contains("finish"))
                .unwrap();
            assert!(*call < *end && *end < *delivery);
        }
        assert!(!entry.instructions.iter().any(
            |i| matches!(i.operation, Operation::Drop { owner: dropped } if dropped == *owner)
        ));
        let finish = named(&program, "finish");
        let owner = finish
            .block(finish.entry_block().unwrap())
            .unwrap()
            .parameters[0];
        assert!(matches!(owner, EntityId::Value(_)));
        let drops = finish.instructions.iter().enumerate().filter_map(|(i, instruction)| {
        matches!(instruction.operation, Operation::Drop { owner: dropped } if EntityId::Value(dropped) == owner).then_some(i)
    }).collect::<Vec<_>>();
        let [drop] = drops.as_slice() else {
            panic!("final consumer drops the whole owner once")
        };
        assert!(
            finish.instructions[..*drop]
                .iter()
                .any(|i| matches!(i.operation, Operation::DirectCall { .. }))
        );
    }

    #[test]
    fn borrow_value_field_copyable_single() {
        check(single(COPYABLE).unwrap(), true);
    }
    #[test]
    fn borrow_value_field_copyable_unit() {
        check(unit(COPYABLE).unwrap(), true);
    }
    #[test]
    fn borrow_value_field_string_single() {
        check(single(STRING).unwrap(), false);
    }
    #[test]
    fn borrow_value_field_string_unit() {
        check(unit(STRING).unwrap(), false);
    }
    #[test]
    fn borrow_value_field_clone_controls() {
        for program in [single(CLONE), unit(CLONE)] {
            let program = program.unwrap();
            verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
            assert!(
                named(&program, "observe")
                    .instructions
                    .iter()
                    .any(|i| matches!(i.operation, Operation::StringClone { .. }))
            );
        }
    }
    #[test]
    fn borrow_value_field_owned_generic_nested_boundaries() {
        for source in [
            "value class Holder(val text: String)\nfun view(other: String, source: String): borrow String from source = source\nfun observe(holder: Holder) { val other = \"other\"; borrow val alias = view(source = (holder.text), other = other); println(alias) }\nfun entry() { val holder = Holder(\"text\"); observe(holder) }",
            "value class Holder(val text: String)\nfun observe(holder: Holder) { val action: () -> Unit = { -> println(holder.text) }; action() }\nfun entry() { val holder = Holder(\"text\"); observe(holder) }",
            "value class Holder(val text: String)\nfun view(text: String): borrow String from text = text\nfun observe(holder: Holder) { borrow val alias = view(holder.text); println(alias) }\nfun entry() { val holder = Holder(\"text\"); observe(holder) }",
            "value class Holder(val text: String)\nfun entry() { val holder = Holder(\"text\"); val action: () -> Unit = { -> println(holder.text) }; action() }",
            "value class Holder(val text: String)\nfun view(value: Holder): borrow Holder from value = value\nfun entry() { val holder = Holder(\"text\"); borrow val alias = view(holder); println(alias.text) }",
            "value class Holder<T>(val text: T)\nfun observe(holder: Holder<String>) { println(holder.text) }\nfun entry() { val holder = Holder(\"text\"); observe(holder) }",
        ] {
            assert_eq!(
                unit(source).err().expect("bounded source rejection").kind,
                LoweringErrorKind::UnsupportedNode,
                "{source}"
            );
        }
    }

    /// SPEC-1394：途经值类的多层字段逐层借用，打印后逐层归还，不复制。
    #[test]
    fn borrow_value_field_nested_string_is_lent_in_place() {
        let program = unit(
            "value class Inner(val text: String)\nvalue class Outer(val inner: Inner)\nfun observe(outer: Outer) { println(outer.inner.text) }\nfun entry() { val outer = Outer(Inner(\"text\")); observe(outer) }",
        )
        .unwrap();
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let f = named(&program, "observe");
        let lent = f
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::SharedFieldLoan { .. }))
            .map(|i| i.results[0])
            .collect::<Vec<_>>();
        assert_eq!(lent.len(), 2);
        let ended = f
            .instructions
            .iter()
            .filter_map(|i| match i.operation {
                Operation::BorrowEnd { loan } => Some(EntityId::Loan(loan)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(ended, [lent[1], lent[0]]);
        assert!(
            !f.instructions
                .iter()
                .any(|i| matches!(i.operation, Operation::StringClone { .. }))
        );
    }

    #[test]
    fn borrow_value_field_existing_capture_controls() {
        for (name, source, _) in crate::native_borrow_value_field_cases::unit_controls() {
            let program = unit(source).unwrap_or_else(|error| panic!("{name}: {error:?}"));
            verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
        }
    }

    #[test]
    fn borrow_value_field_copyable_projection_and_non_source() {
        for (name, source, _) in crate::native_borrow_value_field_cases::cases()
            .into_iter()
            .take(2)
        {
            for program in [single(source), unit(source)] {
                let program = program.unwrap_or_else(|error| panic!("{name}: {error:?}"));
                verify_program(&program).unwrap();
                crate::llvm::render_verified_program(&program).unwrap();
                let f = named(&program, "observe");
                let parent = f.block(f.entry_block().unwrap()).unwrap().parameters[0];
                let children = f
                    .instructions
                    .iter()
                    .filter_map(|i| {
                        if let Operation::SharedFieldLoan { base, .. } = i.operation {
                            assert_eq!(EntityId::Loan(base), parent, "no nested child loan");
                            Some(i.results[0])
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>();
                assert_eq!(children.len(), 1);
                if name == "copyable-projection" {
                    assert!(
                        f.instructions
                            .iter()
                            .any(|i| matches!(i.operation, Operation::AggregateProject { .. }))
                    );
                } else {
                    let (call, source) = f
                        .instructions
                        .iter()
                        .enumerate()
                        .find_map(|(index, i)| {
                            if let Operation::BorrowCall { source, .. } = i.operation {
                                Some((index, source))
                            } else {
                                None
                            }
                        })
                        .unwrap();
                    assert_ne!(EntityId::Loan(source), children[0]);
                    let end = f.instructions.iter().position(|i| matches!(i.operation, Operation::BorrowEnd { loan } if EntityId::Loan(loan) == children[0])).unwrap();
                    assert!(call < end);
                    assert!(
                        f.instructions[end + 1..]
                            .iter()
                            .any(|i| matches!(i.operation, Operation::PrintString { .. }))
                    );
                }
            }
        }
    }

    #[test]
    fn borrow_value_field_carrier_sources_remain_bounded() {
        use lang_frontend::{
            name_resolution::SourceUnitInput, source::SourceMap,
            type_checking::standard_environments,
        };
        for call in ["take(holder.items, 1)", "holder.items.prefix(1)"] {
            let mut sources = SourceMap::new();
            let standard = format!(
                "{}\nborrow fun <T> List<T>.prefix(count:Int):View<T> from this=rangeView(this,0,count)",
                include_str!("../../../lang-std/koven/algorithms/ranges.ko")
            );
            let (p, provider) =
                super::super::unit_lower_test_support::parsed(&mut sources, "ranges.ko", &standard);
            let source = format!(
                "package app\nimport koven.algorithms.take\nimport koven.algorithms.prefix\nvalue class Holder(val items: List<Int>)\nfun read(part: View<Int>) {{ println(\"bounded\") }}\nfun observe(holder: Holder) {{ read({call}) }}\nfun entry() {{ val holder = Holder(listOf(7)); observe(holder) }}"
            );
            let (q, consumer) =
                super::super::unit_lower_test_support::parsed(&mut sources, "main.ko", &source);
            let inputs = [
                SourceUnitInput::new("std", "koven/algorithms/ranges.ko", p, &provider),
                SourceUnitInput::new("app", "app/main.ko", q, &consumer),
            ];
            let (environment, mut types) = standard_environments();
            types.authorize_range_source(&sources, p).unwrap();
            types.authorize_range_extension_source(&sources, p).unwrap();
            let (names, typed, owned) = super::super::unit_lower_test_support::analyze(
                &sources,
                &inputs,
                &environment,
                &types,
            );
            let error = super::super::unit_lower::lower_scalar_unit_with_entry(
                &sources,
                &inputs,
                &names,
                &types,
                &typed,
                &owned,
                super::super::unit_lower_test_support::declaration(&names, "app", "entry"),
            )
            .err()
            .expect("field child cannot become a carrier source");
            assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode, "{call}");
        }
    }
}

#[test]
fn refined_direct_unit_arguments_preserve_distinct_local_roots() {
    use super::model::{Definition, EntityId, Operation};

    let text = r#"fun make(): Unit { println("make") }
fun choose(borrow left: Unit, borrow right: Unit): Boolean = true
fun entry(): Unit {
    val a = make()
    var b = (a)
    choose(a, b)
    b = a
    when {
        choose(a, b) -> { println("selected") }
        else -> { println("else") }
    }
}
"#;
    let lowered = super::integer_range_value_tests::lower_unit_source(text, false)
        .expect("ordinary Unit arguments lower");
    verify_program(&lowered.program).expect("SSA verifies");
    let main = lowered.program.modules[0].function(lowered.entry).unwrap();
    let definition = |entity| {
        let Definition::InstructionResult { instruction, .. } =
            main.entity(entity).unwrap().definition
        else {
            panic!("expected an instruction result")
        };
        &main.instruction(instruction).unwrap().operation
    };
    let calls = main
        .instructions
        .iter()
        .filter_map(|instruction| match &instruction.operation {
            Operation::DirectCall { arguments, .. } if arguments.len() == 2 => Some(arguments),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 2);
    let owners = calls
        .into_iter()
        .map(|arguments| {
            arguments
                .iter()
                .map(|&loan| {
                    let Operation::BorrowBegin { place, .. } = definition(loan) else {
                        panic!("Unit argument borrows its local")
                    };
                    let Operation::RootPlace { owner } = definition(EntityId::Place(*place)) else {
                        panic!("Unit local has a root place")
                    };
                    *owner
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert_ne!(
        owners[0][0], owners[0][1],
        "initialization keeps the locals distinct"
    );
    assert_ne!(
        owners[1][0], owners[1][1],
        "assignment keeps the locals distinct"
    );
    assert_eq!(
        owners[0][0], owners[1][0],
        "the unchanged local keeps its root"
    );
    assert_ne!(
        owners[0][1], owners[1][1],
        "assignment creates a new definition"
    );
}
