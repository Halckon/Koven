//! Map 查询 runtime 合同尚未启用的源码边界。
#[path = "lower_frontend_map_key_return_tests.rs"]
mod map_key_return_tests;
use super::LoweringErrorKind;

#[path = "lower_frontend_map_loop_tests.rs"]
pub(in crate::ssa) mod loop_owner_tests;

#[test]
fn map_nullable_value_owned_remove_uses_exact_existing_slot() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::SymbolKind;

    let analysis = UnitSource::analyze(
        "lowering.ko",
        "class Token(val n: Int)\nfun inspect(inout m: MutableMap<Int, Token?>): Unit {\n val result = m.remove(1)\n}",
    )
    .expect("original nullable remove source passes complete Unit frontend admission");
    analysis.assert_frontend_clean();
    let declaration = analysis.declaration("inspect", SymbolKind::Function);
    let [remove] = analysis.types().map_removes() else {
        panic!("one actual remove")
    };
    assert_eq!(remove.value_type(), remove.result_type());
    assert_eq!(
        analysis.types().expression_type(remove.expression()),
        Some(remove.result_type())
    );
    let span = analysis
        .parsed()
        .ast()
        .expressions()
        .get(remove.expression().expression())
        .unwrap()
        .span();
    let (lowered, routes) =
        crate::ssa::unit_lower::compatibility_census::observe(|| analysis.lower_entry(declaration));
    let (program, entry) = lowered.expect("flattened normal remove");
    assert_flattened_nullable_remove(&program, entry, span);
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let origin = function.origin.span();
    assert!(routes.get("refine").is_some_and(|rows| rows.contains(&(
        function.name.clone(),
        origin.start(),
        origin.end()
    ))));
}

pub(in crate::ssa) fn assert_flattened_nullable_remove(
    program: &crate::ssa::model::Program,
    entry: crate::ssa::model::FunctionId,
    span: lang_frontend::source::Span,
) {
    use crate::ssa::model::{EntityId, EntityType, LoanKind, Operation, Origin, SsaTypeKind};

    crate::ssa::verify::verify_program(program).unwrap();
    crate::llvm::render_verified_program(program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let function = module.function(entry).unwrap();
    let [EntityId::Loan(incoming)] = function
        .block(function.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("one actual incoming map loan");
    };
    let EntityType::Loan {
        kind: LoanKind::Exclusive,
        target,
    } = function.entity(EntityId::Loan(*incoming)).unwrap().ty
    else {
        panic!("actual exclusive map receiver")
    };
    let (_, key, slot) = module.map_container(target).unwrap();
    let Some(SsaTypeKind::NullableHandle { inner }) = module.type_kind(slot) else {
        panic!("canonical nullable storage")
    };
    assert!(matches!(
        module.type_kind(*inner),
        Some(SsaTypeKind::HeapOwner { boxed: false, .. })
    ));
    let [row] = function
        .instructions
        .iter()
        .filter(|row| matches!(row.operation, Operation::MapRemoveInout { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one real remove")
    };
    assert_eq!(row.origin, Origin::Source(span));
    let Operation::MapRemoveInout {
        loan,
        key: actual_key,
    } = row.operation
    else {
        unreachable!()
    };
    assert_eq!(loan, *incoming);
    assert_eq!(
        function.entity(actual_key).unwrap().ty,
        EntityType::Value(key)
    );
    let [value @ EntityId::Value(_)] = row.results.as_slice() else {
        panic!("one removed owner")
    };
    assert_eq!(function.entity(*value).unwrap().ty, EntityType::Value(slot));
    let EntityId::Value(value) = *value else {
        unreachable!()
    };
    assert_eq!(
        function
            .instructions
            .iter()
            .filter(|row| row.operation == Operation::Drop { owner: value })
            .count(),
        1
    );
    assert!(
        function
            .instructions
            .iter()
            .all(|row| row.operation != Operation::BorrowEnd { loan: *incoming })
    );
}

#[test]
fn nullable_remove_wider_storage_and_key_stay_unsupported() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::SymbolKind;
    for (key, value, argument) in [
        ("Int", "Int?", "1"),
        ("Int", "String?", "1"),
        ("Long", "Token?", "1L"),
    ] {
        let text = format!(
            "class Token(val n: Int)\nfun inspect(inout m: MutableMap<{key}, {value}>): Unit {{ val result = m.remove({argument}) }}"
        );
        let analysis = UnitSource::analyze("lowering.ko", &text).expect("legal wider source");
        analysis.assert_frontend_clean();
        let error =
            match analysis.lower_entry(analysis.declaration("inspect", SymbolKind::Function)) {
                Err(error) => error,
                Ok(_) => panic!("bounded slice only"),
            };
        assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode);
        assert_eq!(
            error.span.unwrap().source_id(),
            analysis.parsed().source_id()
        );
    }
}

// The broader ordinary Map mutation route already permits field and captured
// storage. The flattened nullable result must not silently expand to them.
#[test]
fn flattened_nullable_remove_rejects_field_and_captured_roots() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    use lang_frontend::name_resolution::SymbolKind;

    for (label, body) in [
        (
            "field",
            "class Holder(var map: MutableMap<Int, Token?>)\nfun inspect(inout h: Holder): Unit { val result = h.map.remove(1) }",
        ),
        (
            "capture",
            "fun inspect(): Unit { var m = mutableMapOf<Int, Token?>(); val work = { val result = m.remove(1) }; work() }",
        ),
        (
            "persistent-slot",
            "fun inspect(): Unit { var m = mutableMapOf<Int, Token?>(); val work = { m = mutableMapOf<Int, Token?>() }; work(); val result = m.remove(1) }",
        ),
    ] {
        let text = format!("class Token(val n: Int)\n{body}");
        if label == "capture" {
            // This exact ordinary closure is rejected by FE: its captured
            // named receiver cannot grant an exclusive mutation loan. Do
            // not mistake the genuine source diagnostic for a native gate.
            let Err(rejection) = UnitSource::analyze("lowering.ko", &text) else {
                panic!("immutable captured Map receiver must not reach lowering");
            };
            assert!(matches!(rejection.kind, SourceRejectionKind::Diagnostics));
            assert_eq!(
                rejection.report.stages,
                [("parse", 0), ("names", 0), ("types", 0), ("ownership", 1),]
            );
            let [(stage, diagnostic)] = rejection.report.diagnostics.as_slice() else {
                panic!("one exact captured receiver diagnostic");
            };
            assert_eq!(*stage, "ownership");
            assert_eq!(diagnostic.code().to_string(), "L0135");
            assert_eq!(
                diagnostic.message(),
                "captured bindings are immutable in v1 closures"
            );
            let primary = diagnostic.primary_span();
            let receiver = text.find("m.remove(1)").unwrap();
            assert_eq!((receiver, receiver + 1), (109, 110));
            assert_eq!((primary.start(), primary.end()), (receiver, receiver + 1));
            assert_eq!(
                rejection.sources.source_text(primary.source_id()),
                Ok(text.as_str())
            );
            assert_eq!(rejection.sources.slice(primary), Ok("m"));
            continue;
        }
        let analysis = UnitSource::analyze("lowering.ko", &text).expect("legal adjacent source");
        analysis.assert_frontend_clean();
        let error =
            match analysis.lower_entry(analysis.declaration("inspect", SymbolKind::Function)) {
                Err(error) => error,
                Ok(_) => panic!("only an ordinary direct formal or formed local may remove"),
            };
        assert_eq!(
            error.kind,
            LoweringErrorKind::UnsupportedNode,
            "{label}: {error:?}"
        );
        assert_eq!(
            error.span.unwrap().source_id(),
            analysis.parsed().source_id()
        );
    }
}

#[test]
fn map_operands_follow_argument_control_flow() {
    for operation in [
        "m.put(if (true) { 1 } else { 2 }, 3)",
        "m.put(1, if (true) { 3 } else { 4 })",
        "m.get(if (true) { 1 } else { 2 })",
        "m.contains(if (true) { 1 } else { 2 })",
        "m.remove(if (true) { 1 } else { 2 })",
    ] {
        let source = format!(
            "fun entry(): Unit {{\n var m = mutableMapOf<Int, Int>()\n {operation}\n m.size\n}}"
        );
        assert_map_source_lowers(&source);
    }
    for key in ["key", "\"key\".clone()"] {
        let source = format!(
            "fun entry(): Unit {{\n var m = mutableMapOf<String, Int>()\n val key = \"key\".clone()\n m.put({key}, if (true) {{ 3 }} else {{ 4 }})\n m.size\n}}"
        );
        assert_map_source_lowers(&source);
    }
}

#[test]
fn map_mutation_collects_drop_glue_before_abort() {
    for (declarations, body) in [
        (
            "class Resource(val n: Int) { deinit() { println(\"drop\") } }",
            "var m = mutableMapOf<Int, Resource>()\n m.put(1, Resource(1))\n error(\"stop\")",
        ),
        (
            "",
            "var m = mutableMapOf<String, Int>()\n val key = \"key\".clone()\n m.remove(key)\n error(key)",
        ),
    ] {
        let source = format!("{declarations}\nfun entry(): Unit {{\n {body}\n}}");
        assert_map_source_lowers(&source);
    }
}

#[test]
fn map_put_control_exit_mixed_return_key() {
    let source = "fun suffix(): Unit { println(\"suffix\") }\nfun inspect(own flag: Boolean): Unit {\n var m = mutableMapOf<Int, Int>()\n m.put(if (flag) { return } else { 8 }, 8)\n suffix()\n m.size\n}\nfun entry(): Unit { inspect(false); inspect(true) }";
    let program = assert_map_source_lowers(source);
    assert_map_put_count(&program, 1);
}

#[test]
fn map_put_control_exit_mixed_return_value() {
    let source = "fun suffix(): Unit { println(\"suffix\") }\nfun inspect(own flag: Boolean): Unit {\n var m = mutableMapOf<Int, Int>()\n m.put(1, if (flag) { return } else { 8 })\n suffix()\n m.size\n}\nfun entry(): Unit { inspect(false); inspect(true) }";
    let program = assert_map_source_lowers(source);
    assert_map_put_count(&program, 1);
}

#[test]
fn map_put_control_exit_mixed_reversed_key() {
    let source = "fun suffix(): Unit { println(\"suffix\") }\nfun inspect(own flag: Boolean): Unit {\n var m = mutableMapOf<Int, Int>()\n m.put(if (flag) { 8 } else { return }, 8)\n suffix()\n m.size\n}\nfun entry(): Unit { inspect(false); inspect(true) }";
    let program = assert_map_source_lowers(source);
    assert_map_put_count(&program, 1);
}

#[test]
fn map_put_control_exit_mixed_reversed_value() {
    let source = "fun suffix(): Unit { println(\"suffix\") }\nfun inspect(own flag: Boolean): Unit {\n var m = mutableMapOf<Int, Int>()\n m.put(1, if (flag) { 8 } else { return })\n suffix()\n m.size\n}\nfun entry(): Unit { inspect(false); inspect(true) }";
    let program = assert_map_source_lowers(source);
    assert_map_put_count(&program, 1);
}

#[test]
fn map_put_control_exit_both_return_key() {
    let source = "fun suffix(): Unit { println(\"suffix\") }\nfun inspect(own flag: Boolean): Unit {\n var m = mutableMapOf<Int, Int>()\n m.put(if (flag) { return } else { return }, 8)\n suffix()\n m.size\n}\nfun entry(): Unit { inspect(false); inspect(true) }";
    let program = assert_map_source_lowers(source);
    assert_map_put_count(&program, 0);
}

#[test]
fn map_put_control_exit_both_return_value() {
    let source = "fun suffix(): Unit { println(\"suffix\") }\nfun inspect(own flag: Boolean): Unit {\n var m = mutableMapOf<Int, Int>()\n m.put(1, if (flag) { return } else { return })\n suffix()\n m.size\n}\nfun entry(): Unit { inspect(false); inspect(true) }";
    let program = assert_map_source_lowers(source);
    assert_map_put_count(&program, 0);
}

#[test]
fn map_put_control_exit_direct_return_key() {
    let source = "fun suffix(): Unit { println(\"suffix\") }\nfun inspect(own flag: Boolean): Unit {\n var m = mutableMapOf<Int, Int>()\n m.put(return, 8)\n suffix()\n m.size\n}\nfun entry(): Unit { inspect(false); inspect(true) }";
    let program = assert_map_source_lowers(source);
    assert_map_put_count(&program, 0);
}

#[test]
fn map_put_control_exit_direct_return_value() {
    let source = "fun suffix(): Unit { println(\"suffix\") }\nfun inspect(own flag: Boolean): Unit {\n var m = mutableMapOf<Int, Int>()\n m.put(1, return)\n suffix()\n m.size\n}\nfun entry(): Unit { inspect(false); inspect(true) }";
    let program = assert_map_source_lowers(source);
    assert_map_put_count(&program, 0);
}

#[test]
fn map_put_control_exit_key_then_value() {
    let source = "fun inspect(own flag: Boolean, own other: Boolean): Unit {\n var m = mutableMapOf<Int, Int>()\n m.put(if (flag) { return } else { 8 }, if (other) { return } else { 8 })\n m.size\n}\nfun entry(): Unit { inspect(false, false); inspect(false, true); inspect(true, false); inspect(true, true) }";
    let program = assert_map_source_lowers(source);
    assert_map_put_count(&program, 1);
}

fn assert_map_put_count(program: &crate::ssa::model::Program, expected: usize) {
    use crate::ssa::model::Operation;
    let function = program
        .modules
        .iter()
        .flat_map(|module| &module.functions)
        .find(|function| function.name.contains("inspect"))
        .unwrap();
    assert_eq!(
        function
            .instructions
            .iter()
            .filter(|instruction| matches!(instruction.operation, Operation::MapPut { .. }))
            .count(),
        expected
    );
    if expected == 0 {
        assert!(
            !function
                .instructions
                .iter()
                .any(|instruction| matches!(instruction.operation, Operation::DirectCall { .. })),
            "a fully diverged put must not lower the suffix call"
        );
    }
}

fn assert_map_source_lowers(source: &str) -> crate::ssa::model::Program {
    lower_map_unit(source, "entry").0
}

fn lower_map_unit(
    source: &str,
    entry_name: &str,
) -> (
    crate::ssa::model::Program,
    crate::native_tests::boxed_enum_tests::unit_source::UnitSource,
) {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::SymbolKind;

    let analysis = UnitSource::analyze("lowering.ko", source)
        .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    analysis.assert_frontend_clean();
    let declaration = analysis.declaration(entry_name, SymbolKind::Function);
    let (program, entry) = analysis
        .lower_entry(declaration)
        .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    assert_eq!(
        program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap()
            .origin,
        crate::ssa::model::Origin::Source(analysis.declaration_span(declaration))
    );
    crate::llvm::render_verified_program(&program)
        .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    (program, analysis)
}

#[test]
fn map_remove_temporary_null_comparison_inspects_real_drop_facts() {
    use lang_frontend::{
        ownership_checking::{UnitDropPoint, UnitDropTarget},
        parser::{BinaryOperator, Expression, LiteralKind},
    };
    let source = "fun entry() { var m = mutableMapOf<Int, String>(); m.put(1, \"text\".clone()); val present = m.remove(1) != null; if (present) { println(\"present\") } }";
    let (_, analysis) = lower_map_unit(source, "entry");
    let [remove] = analysis.types().map_removes() else {
        panic!("one original Map remove descriptor")
    };
    let removed = remove.expression();
    let drops = analysis
        .ownership()
        .drops()
        .iter()
        .filter(|fact| fact.target() == UnitDropTarget::Temporary(removed))
        .collect::<Vec<_>>();
    assert_eq!(
        drops.len(),
        1,
        "frontend publishes the actual result cleanup"
    );
    let UnitDropPoint::AfterBinaryOperands(comparison) = drops[0].point() else {
        panic!("the original temporary is cleaned after the null comparison operands")
    };
    assert_eq!(comparison.source_unit(), removed.source_unit());
    assert_eq!(
        removed.source_unit(),
        analysis.names().names().index().source_units()[0].id()
    );
    let expressions = analysis.parsed().ast().expressions();
    let Expression::Binary {
        left,
        operator: BinaryOperator::NotEqual,
        right,
        ..
    } = expressions.get(comparison.expression()).unwrap().payload()
    else {
        panic!("the fact belongs to the original non-null comparison")
    };
    assert_eq!(*left, removed.expression());
    assert!(matches!(
        expressions.get(*right).unwrap().payload(),
        Expression::Literal(LiteralKind::Null)
    ));
    assert_eq!(
        drops[0].value_origin(),
        expressions.get(removed.expression()).unwrap().span()
    );
    assert_eq!(
        analysis.types().expression_type(removed),
        Some(remove.result_type())
    );
}

#[test]
fn map_remove_single_for_guarded_owner_is_carried() {
    let source =
        include_str!("../../tests/fixtures/owned-null-cleanup-0296/single-loop-boundary.ko");
    loop_owner_tests::unit_identity::check_guarded_original(source);
}

pub(in crate::ssa) mod return_control_tests {
    //! SPEC-0241: original enum condition facts and explicit limits through strict Unit.
    use super::super::Operation;
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use crate::native_tests::return_control_tests::guide_litmus_04;
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{LoanKind, UnitLoanTarget},
        type_checking::{ExpressionCategory, ParameterMode, UnitConstructionTarget},
    };

    #[test]
    fn guide_litmus_04_uses_three_boolean_tag_tests_without_constructing_a_condition() {
        let analysis = UnitSource::analyze("lowering.ko", guide_litmus_04())
            .expect("the exact Guide example passes strict Unit admission");
        analysis.assert_frontend_clean();
        let declaration = analysis.declaration("area", SymbolKind::Function);
        let (program, _) = analysis
            .lower_entry(declaration)
            .expect("exact Guide example lowers");
        let instructions = program
            .modules
            .iter()
            .flat_map(|module| &module.functions)
            .flat_map(|function| &function.instructions)
            .collect::<Vec<_>>();
        assert_eq!(
            instructions
                .iter()
                .filter(|instruction| matches!(
                    instruction.operation,
                    Operation::TaggedDiscriminant { .. }
                ))
                .count(),
            3
        );
        assert_eq!(
            instructions
                .iter()
                .filter(|instruction| matches!(instruction.operation, Operation::Compare { .. }))
                .count(),
            3
        );
        assert!(
            !instructions.iter().any(|instruction| matches!(
                instruction.operation,
                Operation::TaggedConstruct { .. }
            ))
        );
        crate::llvm::render_verified_program(&program)
            .expect("Boolean conditions verify through LLVM");
    }

    #[test]
    fn direct_enum_case_call_argument_has_temporary_loan_and_verified_ssa() {
        let analysis = UnitSource::analyze(
        "lowering.ko",
        "enum class Shape { Point }\nfun take(shape: Shape): Int = 0\nfun entry(): Int = take(Shape.Point)",
    )
    .expect("the original direct enum case Borrow source passes strict Unit admission");
        analysis.assert_frontend_clean();
        assert!(analysis.ownership().deferred().is_empty());
        let [source] = analysis.names().names().index().source_units() else {
            panic!("one original memory document");
        };
        assert_eq!(source.source_id(), analysis.parsed().source_id());
        assert_eq!(
            source.key(),
            &lang_frontend::name_resolution::SourceUnitKey::MemoryDocument
        );
        assert_eq!(
            analysis.sources().source_name(source.source_id()),
            Ok("lowering.ko")
        );
        let construction = analysis
            .types()
            .constructions()
            .iter()
            .find(|construction| {
                assert_eq!(construction.expression().source_unit(), source.id());
                let node = analysis
                    .parsed()
                    .ast()
                    .expressions()
                    .get(construction.expression().expression())
                    .unwrap();
                analysis.sources().slice(node.span()) == Ok("Shape.Point")
            })
            .expect("original direct enum case construction");
        assert!(matches!(
            construction.target(),
            UnitConstructionTarget::EnumCase(_)
        ));
        assert!(construction.arguments().is_empty());
        let operand = construction.expression();
        let loans = analysis
            .ownership()
            .loans()
            .iter()
            .filter(|loan| loan.argument() == operand)
            .collect::<Vec<_>>();
        assert_eq!(loans.len(), 1);
        let loan = loans[0];
        assert_eq!(loan.kind(), LoanKind::Shared);
        assert_eq!(loan.target(), &UnitLoanTarget::Temporary(operand));
        let call = analysis
            .types()
            .call(loan.call())
            .expect("real outer take call");
        assert_eq!(call.expression().source_unit(), source.id());
        assert_eq!(call.arguments().len(), 1);
        assert_eq!(
            (call.arguments()[0].mode(), call.arguments()[0].category()),
            (ParameterMode::Borrow, ExpressionCategory::Temporary)
        );
        let call_span = analysis
            .parsed()
            .ast()
            .expressions()
            .get(call.expression().expression())
            .unwrap()
            .span();
        assert_eq!(analysis.sources().slice(call_span), Ok("take(Shape.Point)"));
        assert_eq!(loan.end_span(), call_span);
        // UnitLoanFact's public contract ends a successful synchronous loan at call return;
        // unlike the legacy API, Unit represents that endpoint on the same loan fact.
        let ends = analysis
            .ownership()
            .loans_ending_at(call.expression())
            .filter(|end| end.argument() == operand)
            .collect::<Vec<_>>();
        assert_eq!(ends.len(), 1);
        assert!(std::ptr::eq(ends[0], loan));
        assert_eq!(ends[0].call(), call.expression());
        assert_eq!(ends[0].end_span(), call_span);
        for (name, original_declaration) in [
            ("take", "fun take(shape: Shape): Int = 0"),
            ("entry", "fun entry(): Int = take(Shape.Point)"),
        ] {
            let declaration = analysis.declaration(name, SymbolKind::Function);
            let span = analysis.declaration_span(declaration);
            assert_eq!(analysis.sources().slice(span), Ok(original_declaration));
            let (program, root) = analysis
                .lower_entry(declaration)
                .expect("the original direct case Borrow source lowers from each real root");
            let function = program
                .module(root.module())
                .and_then(|module| module.function(root))
                .expect("the real root belongs to its own lowered Program");
            assert_eq!(function.origin, crate::ssa::model::Origin::Source(span));
            assert!(!function.blocks.is_empty(), "the real root has a body");
            crate::ssa::verify::verify_program(&program)
                .expect("each original root independently verifies through SSA");
            if name == "entry" {
                assert_eq!(
                    program
                        .modules
                        .iter()
                        .flat_map(|module| &module.functions)
                        .flat_map(|function| &function.instructions)
                        .filter(|instruction| matches!(
                            instruction.operation,
                            Operation::TaggedConstruct { .. }
                        ))
                        .count(),
                    1
                );
            }
            // No native entry wrapper: take has its original Borrow parameter.
            crate::llvm::render_verified_program(&program)
                .expect("each direct enum case Borrow root verifies through LLVM");
        }
    }

    #[test]
    fn grouped_copyable_enum_case_uses_the_same_tag_match() {
        let source = r#"
enum class Flag { On, Off }
fun score(s: Flag): Int = when (s) { (Flag.On) -> 1; else -> 0 }
fun main(): Unit {
    if (score(Flag.On) == 1 && score(Flag.Off) == 0) { println("match") }
}
"#;
        let output = crate::native_tests::emit_link_and_run("grouped-enum-case.ko", source, "main");
        crate::native_tests::boxed_enum_tests::assert_success(&output, b"match\n");
    }

    #[test]
    fn enum_candidates_compare_whole_values() {
        // SPEC-1572：可复制枚举按值比较，MoveOnly 枚举对无载荷 case 只比较判别值。
        // SPEC-1573：MoveOnly 枚举的其他候选借用两侧比较整个值。
        for (source, condition) in [
            (
                "enum class Flag { On, Off }\nfun score(s: Flag, other: Flag): Int = when (s) { other -> 1; else -> 0 }",
                "other",
            ),
            (
                "enum class Flag { On(item: Int), Off }\nfun score(s: Flag): Int = when (s) { Flag.On(1) -> 1; else -> 0 }",
                "Flag.On(1)",
            ),
            (
                "enum class Flag { On(text: String), Off }\nfun score(own s: Flag): Int = when (s) { Flag.Off -> 1; else -> 0 }",
                "Flag.Off",
            ),
            (
                "enum class Flag { On(text: String), Off }\nfun score(s: Flag, other: Flag): Int = when (s) { other -> 1; else -> 0 }",
                "other",
            ),
        ] {
            let analysis = UnitSource::analyze("lowering.ko", source)
                .expect("each original negative source passes strict Unit admission");
            analysis.assert_frontend_clean();
            assert!(analysis.ownership().deferred().is_empty());
            let [document] = analysis.names().names().index().source_units() else {
                panic!("one original MemoryDocument");
            };
            assert_eq!(
                document.key(),
                &lang_frontend::name_resolution::SourceUnitKey::MemoryDocument
            );
            assert_eq!(document.source_id(), analysis.parsed().source_id());
            assert_eq!(
                analysis.sources().source_name(document.source_id()),
                Ok("lowering.ko")
            );
            assert_eq!(
                analysis.sources().source_text(document.source_id()),
                Ok(source)
            );
            if condition == "Flag.Off" {
                // 主体在最后一次使用后即析构，判别值须先取快照。
                assert!(
                analysis.ownership().drops().iter().any(|fact| {
                    let lang_frontend::ownership_checking::UnitDropPoint::AfterExpression(
                        expression,
                    ) = fact.point()
                    else {
                        return false;
                    };
                    let node = analysis.parsed().ast().expressions()
                        .get(expression.expression()).unwrap();
                    if expression.source_unit() != document.id()
                        || analysis.sources().slice(node.span()) != Ok("s")
                        || !matches!(node.payload(), lang_frontend::parser::Expression::Name)
                    {
                        return false;
                    }
                    analysis.names().names().references().iter().any(|reference| {
                        reference.source_unit() == document.id()
                            && reference.span() == node.span()
                            && matches!(reference.target(),
                                lang_frontend::name_resolution::UnitReferenceTarget::Symbol(root)
                                    if fact.target() == lang_frontend::ownership_checking::UnitDropTarget::Named(*root))
                    })
                }),
                "original last-use subject cleanup must require a tag snapshot"
            );
                assert!(!analysis.ownership().drops().iter().any(|fact| matches!(
                fact.point(),
                lang_frontend::ownership_checking::UnitDropPoint::WhenComparisonCompleted { .. }
                    | lang_frontend::ownership_checking::UnitDropPoint::WhenAlternativeNoMatch { .. }
            )), "the enum fixture must not fail at the String comparison cleanup guard");
            }
            let declaration = analysis.declaration("score", SymbolKind::Function);
            assert_eq!(
                analysis
                    .sources()
                    .slice(analysis.declaration_span(declaration)),
                Ok(&source[source.find("fun score").unwrap()..])
            );
            let (program, _) = analysis.lower_entry(declaration).expect(source);
            crate::ssa::verify::verify_program(&program).expect(source);
            if condition == "Flag.Off" {
                let program = format!(
                    "{source}\nfun main(): Unit {{ if (score(Flag.Off) == 1 && score(Flag.On(\"a\" + \"b\")) == 0) {{ println(\"match\") }} }}"
                );
                let output =
                    crate::native_tests::emit_link_and_run("move-only-case.ko", &program, "main");
                crate::native_tests::boxed_enum_tests::assert_success(&output, b"match\n");
            }
        }
    }
}
