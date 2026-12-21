//! Complete tagged construction/projection/drop positive and negative cases.

use super::*;

#[test]
fn direct_result_value_field_projection_stays_on_the_ok_edge() {
    use crate::ssa::unit_lower_test_support as support;
    use lang_frontend::{name_resolution::SourceUnitInput, type_checking::standard_environments};

    let mut sources = SourceMap::new();
    let (result_id, result) = support::parsed(
        &mut sources,
        "result.ko",
        include_str!("../../../../lang-std/koven/core/result.ko"),
    );
    let (app_id, app) = support::parsed(
        &mut sources,
        "app.ko",
        r#"package app
value class Reading(val code: Int, val stamp: Long)
fun relay(incoming: Result<Reading, Int>): Result<Long, Int> {
    return Ok(((incoming?)).stamp)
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
    let (program, entry) = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types,
        &typed,
        &owned,
        support::declaration(&names, "app", "relay"),
    )
    .unwrap();
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let TerminatorKind::Conditional { when_true, .. } =
        &function.blocks[0].terminator.as_ref().unwrap().kind
    else {
        panic!("the propagation branches on the Result tag");
    };
    let projections = function
        .instructions
        .iter()
        .filter(|instruction| matches!(instruction.operation, Operation::AggregateProject { .. }))
        .collect::<Vec<_>>();
    let [projection] = projections.as_slice() else {
        panic!("only the continuing edge reads the field");
    };
    assert!(matches!(
        projection.operation,
        Operation::AggregateProject { field: 1, .. }
    ));
    assert_eq!(projection.block, when_true.target);
    let [EntityId::Value(field)] = projection.results.as_slice() else {
        panic!("a Copyable field is returned by value");
    };
    assert!(function.instructions.iter().any(|instruction| {
        instruction.block == projection.block
            && matches!(&instruction.operation, Operation::AggregateConstruct { fields, .. }
                if fields == &[*field])
    }));
    crate::llvm::render_verified_program(&program).unwrap();
}

#[test]
fn tagged_payload_construction_place_and_recursive_drop_form_one_linear_flow() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("tagged_flow");
    let module = program.module_mut(module_id).expect("module must exist");
    let resource = module.intern_type(SsaTypeKind::Opaque {
        name: "TaggedResource".to_owned(),
        ownership: Ownership::MoveOnly,
    });
    let payload_ty = module
        .add_aggregate_type("Event.Some.payload", vec![resource])
        .expect("payload must be valid");
    let tagged = module
        .add_tagged_union_type("Event", vec![payload_ty])
        .expect("tagged union must be valid");
    let (function_id, entry, parameters) =
        add_function(module, "tagged", &[resource], Vec::new(), &origin);
    let resource = parameters[0];
    let function = module
        .function_mut(function_id)
        .expect("function must exist");
    let payload_value = value(
        append(
            function,
            entry,
            Operation::AggregateConstruct {
                aggregate: payload_ty,
                fields: vec![resource],
            },
            vec![EntityType::Value(payload_ty)],
            &origin,
        )
        .1[0],
    );
    let tagged_value = value(
        append(
            function,
            entry,
            Operation::TaggedConstruct {
                tagged,
                variant: 0,
                payload: payload_value,
            },
            vec![EntityType::Value(tagged)],
            &origin,
        )
        .1[0],
    );
    append(
        function,
        entry,
        Operation::TaggedPayloadPlace {
            owner: tagged_value,
            variant: 0,
        },
        vec![EntityType::Place(payload_ty)],
        &origin,
    );
    append(
        function,
        entry,
        Operation::Drop {
            owner: tagged_value,
        },
        Vec::new(),
        &origin,
    );
    terminate(function, entry, &origin);

    verify_program(&program).expect("valid tagged owner flow must verify");
    let rendered = render_program(&program);
    assert_diagnostic!(rendered.contains("tagged.construct"), "{rendered}");
    assert_diagnostic!(rendered.contains("tagged.payload_place"), "{rendered}");
}

#[test]
fn tagged_operations_reject_out_of_range_case_and_wrong_payload_type() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("invalid_tagged");
    let module = program.module_mut(module_id).expect("module must exist");
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let expected_payload = module
        .add_aggregate_type("Expected.payload", vec![integer])
        .expect("payload must be valid");
    let wrong_payload = module
        .add_aggregate_type("Wrong.payload", Vec::new())
        .expect("payload must be valid");
    let tagged = module
        .add_tagged_union_type("Expected", vec![expected_payload])
        .expect("tagged union must be valid");
    let (function_id, entry, parameters) = add_function(
        module,
        "invalid_tagged",
        &[wrong_payload, tagged],
        Vec::new(),
        &origin,
    );
    let payload = parameters[0];
    let tagged_owner = parameters[1];
    let function = module
        .function_mut(function_id)
        .expect("function must exist");
    let (wrong_construct, _) = append(
        function,
        entry,
        Operation::TaggedConstruct {
            tagged,
            variant: 0,
            payload,
        },
        vec![EntityType::Value(tagged)],
        &origin,
    );
    let (wrong_case, _) = append(
        function,
        entry,
        Operation::TaggedPayloadPlace {
            owner: tagged_owner,
            variant: 1,
        },
        vec![EntityType::Place(expected_payload)],
        &origin,
    );
    terminate(function, entry, &origin);

    let errors = errors(&program);
    for instruction in [wrong_construct, wrong_case] {
        assert!(has_error_at(&errors, instruction, |kind| matches!(
            kind,
            VerifyErrorKind::OperationContract { .. }
        )));
    }
}

#[test]
fn tagged_take_requires_the_matching_guard_for_its_incoming_owner() {
    use crate::ssa::model::{ComparisonOperator, ScalarConstant};

    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("tagged_take");
    let module = program.module_mut(module_id).unwrap();
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let boolean = module.intern_type(SsaTypeKind::Boolean);
    let resource = module.intern_type(SsaTypeKind::Opaque {
        name: "Resource".to_owned(),
        ownership: Ownership::MoveOnly,
    });
    let payload = module
        .add_aggregate_type("Result.Ok.payload", vec![resource])
        .unwrap();
    let error_payload = module
        .add_aggregate_type("Result.Err.payload", vec![resource])
        .unwrap();
    let tagged = module
        .add_tagged_union_type("Result", vec![payload, error_payload])
        .unwrap();
    let (function_id, entry, parameters) =
        add_function(module, "take", &[tagged], Vec::new(), &origin);
    let function = module.function_mut(function_id).unwrap();
    let owner = parameters[0];
    let result = |ty| vec![EntityType::Value(ty)];
    let (tag_instruction, tag) = append(
        function,
        entry,
        Operation::TaggedDiscriminant { owner },
        result(integer),
        &origin,
    );
    let (expected_instruction, expected) = append(
        function,
        entry,
        Operation::Constant(ScalarConstant::Integer(0)),
        result(integer),
        &origin,
    );
    let condition = append(
        function,
        entry,
        Operation::Compare {
            operator: ComparisonOperator::Equal,
            left: value(tag[0]),
            right: value(expected[0]),
        },
        result(boolean),
        &origin,
    )
    .1[0];
    let yes = function.add_block(result(tagged), origin.clone()).unwrap();
    let no = function.add_block(result(tagged), origin.clone()).unwrap();
    let edge = |target| Edge {
        target,
        arguments: vec![EntityId::Value(owner)],
    };
    function
        .set_terminator(
            entry,
            TerminatorKind::Conditional {
                condition: value(condition),
                when_true: edge(yes),
                when_false: edge(no),
            },
            origin.clone(),
        )
        .unwrap();
    let yes_owner = value(function.block(yes).unwrap().parameters[0]);
    let no_owner = value(function.block(no).unwrap().parameters[0]);
    let (take, taken) = append(
        function,
        yes,
        Operation::TaggedTake {
            owner: yes_owner,
            variant: 0,
        },
        result(payload),
        &origin,
    );
    append(
        function,
        yes,
        Operation::Drop {
            owner: value(taken[0]),
        },
        Vec::new(),
        &origin,
    );
    append(
        function,
        no,
        Operation::Drop { owner: no_owner },
        Vec::new(),
        &origin,
    );
    terminate(function, yes, &origin);
    terminate(function, no, &origin);
    verify_program(&program).expect("true guard transfers the exact tagged owner");

    let function = program
        .module_mut(module_id)
        .unwrap()
        .function_mut(function_id)
        .unwrap();
    function.instructions[expected_instruction.index()].operation =
        Operation::Constant(ScalarConstant::Integer(1));
    let rejected = errors(&program);
    let guard_error = |kind: &VerifyErrorKind| {
        matches!(
            kind,
            VerifyErrorKind::OperationContract {
                reason: "tagged take requires the exact owner from the matching tag-test edge",
            }
        )
    };
    assert!(has_error_at(&rejected, take, guard_error));
    let function = program
        .module_mut(module_id)
        .unwrap()
        .function_mut(function_id)
        .unwrap();
    function.instructions[expected_instruction.index()].operation =
        Operation::Constant(ScalarConstant::Integer(0));
    function.instructions[tag_instruction.index()].operation =
        Operation::Constant(ScalarConstant::Integer(0));
    assert!(has_error_at(&errors(&program), take, guard_error));
}

#[test]
fn builtin_result_propagation_moves_each_allocated_string_without_copying() {
    assert_counted_result_propagation(
        r#"package app
fun input(ok: Boolean): Result<String, String> {
    if (ok) { return Ok("owned-success".clone()) }
    return Err("owned-error".clone())
}
fun propagate(ok: Boolean): Result<String, String> {
    val value = input(ok)?
    return Ok(value)
}
fun main(): Unit {
    val good = propagate(true)
    when (good) {
        is Ok -> println(good.success)
        is Err -> error("unexpected Err")
    }
    val bad = propagate(false)
    when (bad) {
        is Ok -> error("unexpected Ok")
        is Err -> println(bad.error)
    }
}"#,
        b"owned-success\nowned-error\n",
    );
}

#[test]
fn builtin_result_cross_carrier_moves_string_without_reallocating() {
    assert_counted_result_propagation(
        r#"package app
fun input(ok: Boolean): Result<String, String> {
    if (ok) { return Ok("owned-success".clone()) }
    return Err("owned-error".clone())
}
fun propagate(ok: Boolean): Result<Int, String> {
    val value = input(ok)?
    println(value)
    return Ok(42)
}
fun main(): Unit {
    val good = propagate(true)
    when (good) {
        is Ok -> if (good.success != 42) { error("wrong success") }
        is Err -> error("unexpected Err")
    }
    val bad = propagate(false)
    when (bad) {
        is Ok -> error("unexpected Ok")
        is Err -> println(bad.error)
    }
}"#,
        b"owned-success\nowned-error\n",
    );
}

fn assert_counted_result_propagation(source: &str, expected: &[u8]) {
    use crate::ssa::unit_lower_test_support as support;
    use lang_frontend::{name_resolution::SourceUnitInput, type_checking::standard_environments};

    let mut sources = SourceMap::new();
    let (result_id, result) = support::parsed(
        &mut sources,
        "result.ko",
        include_str!("../../../../lang-std/koven/core/result.ko"),
    );
    let (app_id, app) = support::parsed(&mut sources, "app.ko", source);
    let inputs = [
        SourceUnitInput::new("std", "koven/core/result.ko", result_id, &result),
        SourceUnitInput::new("app", "app/Main.ko", app_id, &app),
    ];
    let (mut environment, types) = standard_environments();
    environment
        .authorize_builtin_source(&sources, result_id)
        .unwrap();
    let (names, typed, owned) = support::analyze(&sources, &inputs, &environment, &types);
    let (program, entry) = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types,
        &typed,
        &owned,
        support::declaration(&names, "app", "main"),
    )
    .unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};
    assert_success(&run_counted_allocations_in_order(&llvm, &[0, 1]), expected);
}

#[test]
fn copyable_enum_result_success_preserves_its_tagged_ssa_type() {
    use crate::ssa::unit_lower_test_support as support;
    use lang_frontend::{name_resolution::SourceUnitInput, type_checking::standard_environments};

    let mut sources = SourceMap::new();
    let (result_id, result) = support::parsed(
        &mut sources,
        "result.ko",
        include_str!("../../../../lang-std/koven/core/result.ko"),
    );
    let (app_id, app) = support::parsed(
        &mut sources,
        "app.ko",
        r#"package app
enum class Reading { Found(offset: Int), Missing }
fun copied(incoming: Result<Reading, Int>): Result<Reading, Int> {
    val reading = incoming?
    return Ok(reading)
}
fun moved(own incoming: Result<Reading, String>): Result<Reading, String> {
    val reading = incoming?
    return Ok(reading)
}
fun main(): Unit {
    val a = copied(Result.Ok<Reading, Int>(Reading.Found(4)))
    val b = moved(Result.Ok<Reading, String>(Reading.Missing))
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
    let (program, entry) = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types,
        &typed,
        &owned,
        support::declaration(&names, "app", "main"),
    )
    .unwrap();
    let module = program.module(entry.module()).unwrap();

    for (name, carrier_moves) in [("copied", false), ("moved", true)] {
        let id = support::declaration(&names, "app", name);
        let declaration = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|item| item.id() == id)
            .unwrap();
        let span = app.ast().items().get(declaration.root()).unwrap().span();
        let function = module
            .functions
            .iter()
            .find(|function| function.origin.span() == span)
            .unwrap();
        let TerminatorKind::Conditional { when_true, .. } =
            &function.blocks[0].terminator.as_ref().unwrap().kind
        else {
            panic!("Result propagation tests the active tag");
        };

        let payloads = function
            .instructions
            .iter()
            .filter(|instruction| {
                instruction.block == when_true.target
                    && match instruction.operation {
                        Operation::AggregateCopyExplode { .. } => carrier_moves,
                        Operation::Read { .. } => !carrier_moves,
                        _ => false,
                    }
            })
            .collect::<Vec<_>>();
        let [payload] = payloads.as_slice() else {
            panic!("the Ok edge copies the enum payload exactly once");
        };
        let [EntityId::Value(value)] = payload.results.as_slice() else {
            panic!("the active payload produces one Copyable value");
        };
        let ty = function
            .entity(EntityId::Value(*value))
            .unwrap()
            .ty
            .semantic_type();
        assert!(matches!(
            module.types.get(ty.index()),
            Some(SsaTypeKind::TaggedUnion { .. })
        ));
        assert_eq!(module.type_ownership(ty), Some(Ownership::Copyable));
        let delivered = function
            .instructions
            .iter()
            .filter(|instruction| instruction.block == when_true.target)
            .find_map(|instruction| {
                match (&instruction.operation, instruction.results.as_slice()) {
                    (Operation::Copy { source }, [EntityId::Value(copy)]) if source == value => {
                        Some(*copy)
                    }
                    _ => None,
                }
            })
            .unwrap_or(*value);
        assert!(
            function.instructions.iter().any(|instruction| {
                instruction.block == when_true.target
                    && matches!(&instruction.operation, Operation::AggregateConstruct { fields, .. }
                    if fields == &[delivered])
            }),
            "{name}"
        );
    }
    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
}

#[test]
fn nullable_result_propagation_reads_the_whole_wrapper_on_the_ok_edge() {
    use crate::ssa::unit_lower_test_support as support;
    use lang_frontend::{name_resolution::SourceUnitInput, type_checking::standard_environments};

    let mut sources = SourceMap::new();
    let (result_id, result) = support::parsed(
        &mut sources,
        "result.ko",
        include_str!("../../../../lang-std/koven/core/result.ko"),
    );
    let (app_id, app) = support::parsed(
        &mut sources,
        "app.ko",
        r#"package app
value class Reading(val code: Int, val stamp: Long?)
fun copied(incoming: Result<Int?, Int>): Result<Int?, Int> {
    val payload = incoming?
    return Result.Ok<Int?, Int>(payload)
}
fun moved(own incoming: Result<Int?, String>): Result<Int?, String> {
    val payload = incoming?
    return Result.Ok<Int?, String>(payload)
}
fun copiedUnit(incoming: Result<Unit?, Int>): Result<Unit?, Int> {
    val payload = incoming?
    return Result.Ok<Unit?, Int>(payload)
}
fun projected(incoming: Result<Reading, Int>): Result<Long?, Int> {
    val reading = incoming?
    return Ok(reading.stamp)
}
fun nullableErr(): Unit {
    val carrier = Result.Err<Int?, Int?>(null)
    when (carrier) {
        is Ok -> error("unexpected success")
        is Err -> if (carrier.error == null) { println("empty Err") }
    }
}
fun nullableUnitErr(): Unit {
    val carrier = Result.Err<Unit?, Unit?>(null)
    when (carrier) {
        is Ok -> error("unexpected success")
        is Err -> if (carrier.error == null) { println("empty Err") }
    }
}
enum class UnitLookalike<T, E> {
    Ok(success: T),
    Err(error: E)
}
fun userEnum(): Unit {
    val carrier = UnitLookalike.Ok<Unit?, Int>(null)
    when (carrier) {
        is UnitLookalike.Ok -> if (carrier.success == null) { println("absent") }
        is UnitLookalike.Err -> error("unexpected failure")
    }
}
fun main(): Unit {
    val first = copied(Result.Ok<Int?, Int>(null))
    val second = moved(Result.Ok<Int?, String>(0))
    val third = copiedUnit(Result.Ok<Unit?, Int>(null))
    val fourth = projected(Result.Ok<Reading, Int>(Reading(7, null)))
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
    let (program, entry) = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types,
        &typed,
        &owned,
        support::declaration(&names, "app", "main"),
    )
    .unwrap();
    let module = program.module(entry.module()).unwrap();
    for (name, expected_inner) in [
        (
            "copied",
            SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            },
        ),
        (
            "moved",
            SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            },
        ),
        ("copiedUnit", SsaTypeKind::Unit),
        (
            "projected",
            SsaTypeKind::Integer {
                bits: 64,
                signed: true,
            },
        ),
    ] {
        let declaration = support::declaration(&names, "app", name);
        let item = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|item| item.id() == declaration)
            .unwrap();
        let span = app.ast().items().get(item.root()).unwrap().span();
        let function = module
            .functions
            .iter()
            .find(|function| function.origin.span() == span)
            .unwrap();
        let TerminatorKind::Conditional { when_true, .. } =
            &function.blocks[0].terminator.as_ref().unwrap().kind
        else {
            panic!("Result tag determines the successors");
        };
        let wrappers = function
            .instructions
            .iter()
            .filter(|instruction| {
                match &instruction.operation {
                    Operation::Read { .. } if matches!(name, "copied" | "copiedUnit") => {}
                    Operation::AggregateCopyExplode { .. } if name == "moved" => {}
                    Operation::AggregateProject { field: 1, .. } if name == "projected" => {}
                    _ => return false,
                }
                instruction.results.iter().any(|entity| {
                    let ty = function.entity(*entity).unwrap().ty.semantic_type();
                    matches!(
                        module.types.get(ty.index()),
                        Some(SsaTypeKind::InlineNullable { inner, niche: false })
                            if module.types.get(inner.index()) == Some(&expected_inner)
                    )
                })
            })
            .collect::<Vec<_>>();
        let [wrapper] = wrappers.as_slice() else {
            panic!("one whole inline nullable payload from the active variant");
        };
        assert_eq!(wrapper.block, when_true.target, "{name}");
        if name == "projected" {
            assert!(function.instructions.iter().any(|instruction| {
                instruction.block == when_true.target
                    && matches!(&instruction.operation, Operation::AggregateConstruct { fields, .. }
                        if fields.iter().copied().map(EntityId::Value).eq(wrapper.results.iter().copied()))
            }));
        }
        assert!(
            function.instructions.iter().all(|instruction| !matches!(
                instruction.operation,
                Operation::NullableTake { .. }
            )),
            "Result propagation does not extract the inner nullable payload"
        );
    }
    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();

    // SPEC-1184 admits `Result` `?` propagation with nullable scalar `Err` payloads.
    let err_sym = support::declaration(&names, "app", "nullableErr");
    let (err_p, err_e) = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
        &sources, &inputs, &names, &types, &typed, &owned, err_sym,
    )
    .expect("nullableErr admitted");
    crate::llvm::render_verified_program_with_entry(&err_p, err_e).unwrap();
    for name in ["nullableUnitErr", "userEnum"] {
        let Err(error) = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &types,
            &typed,
            &owned,
            support::declaration(&names, "app", name),
        ) else {
            panic!("{name} must not share trusted Result Ok admission");
        };
        assert_eq!(
            error.kind,
            crate::ssa::LoweringErrorKind::UnsupportedNode,
            "{name}"
        );
    }
}

#[test]
fn active_result_arm_returns_keep_the_whole_carrier_and_exact_cleanup() {
    use crate::ssa::{unit_lower::lower_owned_unit_with_entry, unit_lower_test_support as support};
    use lang_frontend::{
        name_resolution::SourceUnitInput,
        ownership_checking::{UnitDropPoint, UnitDropTarget, owned_compilation_unit_view},
        type_checking::standard_environments,
    };
    use std::collections::BTreeMap;

    let mut sources = SourceMap::new();
    let (result_id, result) = support::parsed(
        &mut sources,
        "result.ko",
        include_str!("../../../../lang-std/koven/core/result.ko"),
    );
    let (source_id, source) = support::parsed(
        &mut sources,
        "main.ko",
        r#"package app
class Guard(val marker: String) { deinit() { println(marker) } }
fun forward(own result: Result<Unit, String>): Result<Unit, String> {
    val outer = Guard("outer")
    when (result) {
        is Ok -> {
            val ok_guard = Guard("ok")
            return (result)
        }
        is Err -> {
            val err_guard = Guard("err")
            return result
        }
    }
}
"#,
    );
    let inputs = [
        SourceUnitInput::new("std", "koven/core/result.ko", result_id, &result),
        SourceUnitInput::new("app", "app/main.ko", source_id, &source),
    ];
    let (mut environment, types) = standard_environments();
    environment
        .authorize_builtin_source(&sources, result_id)
        .unwrap();
    let (names, typed, owned) = support::analyze(&sources, &inputs, &environment, &types);
    let mut exits = BTreeMap::<_, Vec<_>>::new();
    for fact in owned.ownership().drops() {
        if let UnitDropPoint::ControlTransfer(transfer) = fact.point() {
            assert!(matches!(fact.target(), UnitDropTarget::Named(_)));
            exits
                .entry(transfer)
                .or_default()
                .push(sources.slice(fact.value_origin()).unwrap());
        }
    }
    assert_eq!(
        exits.values().map(Vec::as_slice).collect::<Vec<_>>(),
        [&["ok_guard", "outer"][..], &["err_guard", "outer"][..]]
    );

    let unit = owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned)
        .expect("same-analysis unit");
    let (program, entry) =
        lower_owned_unit_with_entry(&unit, support::declaration(&names, "app", "forward"))
            .expect("whole carrier returns");
    verify_program(&program).expect("carrier moves and cleanup verify");
    crate::llvm::render_verified_program(&program).expect("return LLVM verifies");
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let [returned] = function.return_types.as_slice() else {
        panic!("one Result ABI value");
    };
    let mut actual_exits = 0;
    for block in &function.blocks {
        let Some(terminator) = &block.terminator else {
            continue;
        };
        let TerminatorKind::Return { values } = &terminator.kind else {
            continue;
        };
        let [value] = values.as_slice() else {
            panic!("one whole Result value per arm");
        };
        assert_eq!(
            function.entity(EntityId::Value(*value)).unwrap().ty,
            EntityType::Value(*returned)
        );
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|op| op.block == block.id && matches!(op.operation, Operation::Drop { .. }))
                .count(),
            2
        );
        actual_exits += 1;
    }
    assert_eq!(actual_exits, 2);
    assert!(function.instructions.iter().all(|op| !matches!(
        op.operation,
        Operation::TaggedTake { .. } | Operation::TaggedConstruct { .. }
    )));
}

#[test]
fn owned_result_display_receiver_borrows_the_active_field() {
    use crate::ssa::{unit_lower::lower_owned_unit_with_entry, unit_lower_test_support as support};
    use lang_frontend::analysis::{DISPLAY_PATH, append_builtin_display};
    use lang_frontend::{
        lexer::lex, name_resolution::SourceUnitInput,
        ownership_checking::owned_compilation_unit_view, parser::parse_file,
        type_checking::standard_environments,
    };

    let mut sources = SourceMap::new();
    let (mut environment, types) = standard_environments();
    let mut descriptors = Vec::new();
    append_builtin_display(&mut sources, &mut descriptors, &mut environment, "std").unwrap();
    let display_id = descriptors[0].source_id();
    let display = parse_file(&sources, &lex(&sources, display_id).unwrap()).unwrap();
    let (result_id, result) = support::parsed(
        &mut sources,
        "result.ko",
        include_str!("../../../../lang-std/koven/core/result.ko"),
    );
    let (main_id, main) = support::parsed(
        &mut sources,
        "main.ko",
        r#"package app
class Failure(val text: String) : Display {
    override fun toString(): String = text.clone()
}
fun outcome(): Result<Unit, Failure> = Err(Failure("source"))
fun main(): Result<Unit, Failure> {
    val result = outcome()
    when (result) {
        is Ok -> println("unexpected Ok")
        is Err -> println((result.error).toString())
    }
    return result
}
"#,
    );
    let inputs = [
        SourceUnitInput::new("std", DISPLAY_PATH, display_id, &display),
        SourceUnitInput::new("std", "koven/core/result.ko", result_id, &result),
        SourceUnitInput::new("app", "app/main.ko", main_id, &main),
    ];
    environment
        .authorize_builtin_source(&sources, result_id)
        .unwrap();
    let (names, typed, owned) = support::analyze(&sources, &inputs, &environment, &types);
    use lang_frontend::ownership_checking::{
        UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    };
    assert!(owned.ownership().receiver_facts().iter().any(|fact| {
        sources.slice(fact.end_span()).ok() == Some("(result.error).toString()")
            && fact.kind() == UnitReceiverOwnershipKind::SharedLoan
            && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                if place.fields().len() == 1 && place.elements().is_empty())
    }));
    let unit = owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned)
        .expect("same-analysis unit");
    let (program, entry) =
        lower_owned_unit_with_entry(&unit, support::declaration(&names, "app", "main"))
            .expect("borrowed Display receiver lowers");
    verify_program(&program).expect("valid typed SSA");
    crate::llvm::render_verified_program(&program).expect("Display receiver LLVM verifies");

    let module = &program.modules[0];
    let display = module
        .functions
        .iter()
        .find(|function| function.name.contains(".toString."))
        .expect("concrete Display override");
    let instructions = &module.function(entry).unwrap().instructions;
    let (call_index, loan) = instructions
        .iter()
        .enumerate()
        .find_map(|(index, instruction)| match instruction.operation {
            Operation::DirectCall {
                callee,
                receiver: Some(EntityId::Loan(loan)),
                ..
            } if callee == display.id => Some((index, loan)),
            _ => None,
        })
        .expect("Display receives a shared loan");
    let block = instructions[call_index].block;
    let definition = |entity| {
        instructions[..call_index]
            .iter()
            .find(|instruction| instruction.results == [entity] && instruction.block == block)
            .map(|instruction| &instruction.operation)
            .expect("local definition of Display receiver")
    };
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = definition(EntityId::Loan(loan))
    else {
        panic!("Display must borrow the active field");
    };
    let Operation::FieldPlace { base, field: 0 } = definition(EntityId::Place(*place)) else {
        panic!("Display must borrow the first payload field");
    };
    let Operation::TaggedPayloadPlace { owner, variant: 1 } = definition(EntityId::Place(*base))
    else {
        panic!("Display must borrow from the active Err payload");
    };
    let mut ends = instructions
        .iter()
        .enumerate()
        .filter(|(_, instruction)| instruction.operation == Operation::BorrowEnd { loan });
    let (end_index, end) = ends.next().expect("end the Display receiver borrow");
    assert_eq!(end.block, block);
    assert!(end_index > call_index);
    assert!(ends.next().is_none());
    assert!(
        instructions
            .iter()
            .all(|instruction| match instruction.operation {
                Operation::TaggedTake { .. } | Operation::TaggedConstruct { .. } => false,
                Operation::Consume { owner: taken }
                | Operation::RootPlaceTake { owner: taken, .. }
                | Operation::Drop { owner: taken } => taken != *owner,
                _ => true,
            })
    );
}
