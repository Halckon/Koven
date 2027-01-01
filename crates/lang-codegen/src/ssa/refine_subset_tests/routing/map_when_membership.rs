use super::{EntityId, Operation, SourceMap, SourceUnitInput, from_same_producer, lower, parsed};
use crate::ssa::model::{BlockId, Origin, ScalarConstant, TerminatorKind};

#[test]
fn map_when_uses_saved_key_and_retires_receiver_after_comparison() {
    let source = r#"package p
fun key(): Long = 7L
fun table(): Map<Long, Boolean> {
    var values = mutableMapOf<Long, Boolean>()
    values.put(7L, true)
    return values.consume()
}
fun f(): Int = when (key()) {
    !in (table()) -> 2
    else -> 1
}
"#;
    let mut sources = SourceMap::new();
    let (source_id, file) = parsed(&mut sources, "p/main.ko", source);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source_id, &file)];
    let (program, routed) = lower(&sources, &inputs, "f");
    let program = program.expect("typed Map selector with authenticated receiver cleanup");
    crate::ssa::verify::verify_program(&program).expect("Map selector SSA verifies");
    let functions = &program.modules[0].functions;
    let key_start = source.find("fun key(").unwrap();
    let table_start = source.find("fun table(").unwrap();
    let f_start = source.find("fun f(").unwrap();
    let target = |name, start, end| {
        let expected = format!("koven.p.{name}.d");
        let mut candidates = functions.iter().filter(|function| {
            function.name.starts_with(&expected)
                && matches!(&function.origin, Origin::Source(span) if span.source_id() == source_id && start <= span.start() && span.end() <= end && !span.is_empty())
        });
        let function = candidates.next().expect("emitted source declaration");
        assert!(candidates.next().is_none(), "one instance per declaration");
        function
    };
    let function = target("f", f_start, source.len());
    let key_function = target("key", key_start, table_start);
    let map_function = target("table", table_start, f_start);
    assert!(routed.contains(&function.name), "Map selector uses Refine");
    let calls: Vec<_> = function
        .instructions
        .iter()
        .filter(|instruction| matches!(instruction.operation, Operation::DirectCall { .. }))
        .collect();
    let [key_call, map_call] = calls.as_slice() else {
        panic!("one subject call then one Map selector call: {calls:?}");
    };
    assert!(
        matches!(key_call.operation, Operation::DirectCall { callee, .. } if callee == key_function.id)
    );
    assert!(
        matches!(map_call.operation, Operation::DirectCall { callee, .. } if callee == map_function.id)
    );
    let [key] = key_call.results.as_slice() else {
        panic!("subject produces a key");
    };
    let [map] = map_call.results.as_slice() else {
        panic!("selector produces a Map owner");
    };
    let comparisons: Vec<_> = function
        .instructions
        .iter()
        .filter_map(|instruction| match instruction.operation {
            Operation::MapContains { owner, key } => Some((instruction, owner, key)),
            _ => None,
        })
        .collect();
    let [(comparison, owner, compared_key)] = comparisons.as_slice() else {
        panic!("one typed Map membership operation: {comparisons:?}");
    };
    assert!(from_same_producer(function, *compared_key, *key));
    assert!(from_same_producer(function, *owner, *map));
    let drops: Vec<_> = function
        .instructions
        .iter()
        .filter(|instruction| {
            matches!(instruction.operation, Operation::Drop { owner }
                if from_same_producer(function, EntityId::Value(owner), *map))
        })
        .collect();
    let [drop] = drops.as_slice() else {
        panic!("exactly one receiver cleanup: {drops:?}");
    };
    let block = &function.blocks[comparison.block.index()];
    let position = |instruction| {
        block
            .instructions
            .iter()
            .position(|id| *id == instruction)
            .expect("operation in comparison block")
    };
    assert!(position(key_call.id) < position(map_call.id));
    assert!(position(map_call.id) < position(comparison.id));
    assert!(position(comparison.id) < position(drop.id));
    let [EntityId::Value(predicate)] = comparison.results.as_slice() else {
        panic!("comparison produces a boolean value");
    };
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &block.terminator.as_ref().expect("comparison branches").kind
    else {
        panic!("lookup feeds the selector branch");
    };
    assert_eq!(condition, predicate);
    assert_ne!(when_true.target, when_false.target);
    let arm_value = |mut target: BlockId| {
        for _ in &function.blocks {
            let arm = &function.blocks[target.index()];
            let mut constants = arm.instructions.iter().filter_map(|id| {
                match function.instructions[id.index()].operation {
                    Operation::Constant(ScalarConstant::Integer(value)) => Some(value),
                    _ => None,
                }
            });
            if let Some(value) = constants.next() {
                assert!(constants.next().is_none());
                return value;
            }
            let TerminatorKind::Branch(edge) = &arm.terminator.as_ref().expect("arm forwards").kind
            else {
                panic!("selector edge should reach its arm without another predicate");
            };
            target = edge.target;
        }
        panic!("cyclic selector arm");
    };
    assert_eq!(arm_value(when_true.target), 1, "hit takes else for !in");
    assert_eq!(arm_value(when_false.target), 2, "miss selects the !in arm");
}

#[test]
fn borrowed_string_map_when_reuses_both_incoming_shared_slots() {
    for relation in ["in", "!in"] {
        let source = format!(
            "package p\nfun f(borrow word: String, table: Map<String, Int>): Boolean = when (word) {{ {relation} table -> true; else -> false }}"
        );
        let mut sources = SourceMap::new();
        let (source_id, file) = parsed(&mut sources, "p/main.ko", &source);
        for input in [
            SourceUnitInput::new("root", "p/main.ko", source_id, &file),
            SourceUnitInput::memory_document(source_id, &file),
        ] {
            let (program, routed) = lower(&sources, &[input], "f");
            let program = program.expect("authenticated borrowed String Map selector");
            crate::ssa::verify::verify_program(&program).unwrap();
            let function = program.modules[0]
                .functions
                .iter()
                .find(|function| function.name.starts_with("koven.p.f.d"))
                .unwrap();
            assert!(routed.contains(&function.name));
            let comparisons: Vec<_> = function
                .instructions
                .iter()
                .filter_map(|instruction| match instruction.operation {
                    Operation::MapContains { owner, key } => Some((owner, key)),
                    _ => None,
                })
                .collect();
            let [(owner, key)] = comparisons.as_slice() else {
                panic!("one actual comparison");
            };
            let parameters = &function.blocks[function.entry_block().unwrap().index()].parameters;
            let [word, table] = parameters.as_slice() else {
                panic!("two explicit formals");
            };
            assert!(matches!(word, EntityId::Loan(_)) && matches!(table, EntityId::Loan(_)));
            assert!(from_same_producer(function, *key, *word));
            assert!(from_same_producer(function, *owner, *table));
            assert!(
                function
                    .instructions
                    .iter()
                    .all(|instruction| !matches!(instruction.operation, Operation::Drop { .. }))
            );
        }
    }
}

#[test]
fn nullable_int_map_when_uses_saved_full_key_on_the_actual_refine_route() {
    use crate::ssa::model::{EntityType, SsaTypeKind};
    for (relation, early_null) in [("in", false), ("!in", false), ("in", true)] {
        for registered in [false, true] {
            let source = format!(
                r#"package p
fun table(): Map<Int?, Int> {{
    val nullKey: Int? = null
    val zero: Int? = 0
    var values = mutableMapOf<Int?, Int>()
    values.put(nullKey, 11)
    values.put(zero, 22)
    {}
    return values.consume()
}}
fun f(key: Int?): Boolean = when (key) {{
    {}
    {relation} table() -> true
    else -> false
}}
"#,
                if registered {
                    "if (values.get(zero) != 22) { error(\"query\") }"
                } else {
                    ""
                },
                if early_null { "null -> true" } else { "" },
            );
            let mut sources = SourceMap::new();
            let (source_id, file) = parsed(&mut sources, "p/main.ko", &source);
            for input in [
                SourceUnitInput::new("root", "p/main.ko", source_id, &file),
                SourceUnitInput::memory_document(source_id, &file),
            ] {
                let (program, routed) = lower(&sources, &[input], "f");
                let program = program.expect("actual nullable Int Map when selector");
                crate::ssa::verify::verify_program(&program).unwrap();
                let module = &program.modules[0];
                let function = module
                    .functions
                    .iter()
                    .find(|f| f.name.starts_with("koven.p.f.d"))
                    .unwrap();
                assert!(routed.contains(&function.name), "actual Refine route");
                let table = module
                    .functions
                    .iter()
                    .find(|f| f.name.starts_with("koven.p.table.d"))
                    .unwrap();
                let calls: Vec<_> = function
                    .instructions
                    .iter()
                    .filter(|i| matches!(i.operation, Operation::DirectCall { .. }))
                    .collect();
                let [call] = calls.as_slice() else {
                    panic!("exactly one reached Map receiver call in the CFG")
                };
                assert!(
                    matches!(call.operation, Operation::DirectCall { callee, .. } if callee==table.id)
                );
                let [map] = call.results.as_slice() else {
                    panic!("actual Map owner")
                };
                let comparisons: Vec<_> = function
                    .instructions
                    .iter()
                    .filter_map(|i| match i.operation {
                        Operation::MapContains { owner, key } => Some((i, owner, key)),
                        _ => None,
                    })
                    .collect();
                let [(comparison, owner, key)] = comparisons.as_slice() else {
                    panic!("one complete MapContains")
                };
                assert!(from_same_producer(function, *owner, *map));
                let EntityType::Value(key_ty) = function.entity(*key).unwrap().ty else {
                    panic!("full saved Copyable nullable key, not a payload or loan")
                };
                let entry = function.block(function.entry_block().unwrap()).unwrap();
                let [parameter] = entry.parameters.as_slice() else {
                    panic!("exact original f(key) entry formal");
                };
                assert_eq!(
                    function.entity(*parameter).unwrap().ty,
                    EntityType::Loan {
                        kind: crate::ssa::model::LoanKind::Shared,
                        target: key_ty,
                    }
                );
                assert!(
                    parameter_through_copy_and_edges(function, *key, *parameter),
                    "membership observes the original full key parameter, never its unwrapped payload or a fabricated key"
                );

                let map_ty = function.entity(*owner).unwrap().ty.semantic_type();
                assert!(
                    matches!(module.type_kind(map_ty),Some(SsaTypeKind::MapContainer{key,..}) if *key==key_ty)
                );
                let (inner, _) = module
                    .nullable_map_key_payload(key_ty)
                    .expect("authenticated root nullable Int identity");
                if registered {
                    assert_eq!(module.map_result_value(key_ty), Some(inner));
                } else {
                    assert_eq!(module.inline_nullable(key_ty), Some((inner, false)));
                }
                let rows:Vec<_>=function.instructions.iter().filter(|i|matches!(i.operation,Operation::Drop{owner} if from_same_producer(function,EntityId::Value(owner),*map))).collect();
                let [drop] = rows.as_slice() else {
                    panic!("one actual receiver cleanup")
                };
                assert_eq!(call.block, comparison.block);
                assert_eq!(drop.block, comparison.block);
                let comparison_block = &function.blocks[comparison.block.index()];
                let position = |id| {
                    comparison_block
                        .instructions
                        .iter()
                        .position(|actual| *actual == id)
                        .unwrap()
                };
                assert!(position(call.id) < position(comparison.id));
                assert!(position(comparison.id) < position(drop.id));
                if early_null {
                    let (null_edge, present_edge) = match &entry.terminator.as_ref().unwrap().kind {
                        TerminatorKind::NullableBranch {
                            owner,
                            when_null,
                            when_non_null,
                            ..
                        } if !registered => {
                            assert!(parameter_through_copy_and_edges(
                                function,
                                EntityId::Value(*owner),
                                *parameter
                            ));
                            (when_null.target, when_non_null.target)
                        }
                        TerminatorKind::Conditional {
                            condition,
                            when_true,
                            when_false,
                        } if registered => {
                            let projected = EntityId::Value(*condition);
                            let crate::ssa::model::Definition::InstructionResult {
                                instruction,
                                ..
                            } = function.entity(projected).unwrap().definition
                            else {
                                panic!("actual presence projection")
                            };
                            let presence = function.instruction(instruction).unwrap();
                            let Operation::AggregateProject {
                                aggregate,
                                field: 0,
                            } = presence.operation
                            else {
                                panic!(
                                    "registered presence bit, not payload or unrelated predicate"
                                )
                            };
                            assert_eq!(presence.block, entry.id);
                            assert!(parameter_through_copy_and_edges(
                                function,
                                EntityId::Value(aggregate),
                                *parameter
                            ));
                            (when_false.target, when_true.target)
                        }
                        other => panic!("authentic first null selector: {other:?}"),
                    };
                    assert!(
                        !selector_cfg_reaches(function, null_edge, call.block),
                        "null match cannot reach the Map receiver"
                    );
                    assert!(
                        selector_cfg_reaches(function, present_edge, call.block),
                        "the present miss reaches its Map selector"
                    );
                }
            }
        }
    }
}

// Resolve only typed whole-value copies, actual edge transport, and reads
// of the original Shared formal. No computed value, place read, or
// presence/payload projection may qualify just because it has the same type.
fn parameter_through_copy_and_edges(
    f: &crate::ssa::model::Function,
    actual: EntityId,
    expected: EntityId,
) -> bool {
    use crate::ssa::borrow_memory_test_support::borrowed_cleanup_carrier::incoming;
    use crate::ssa::model::{Definition, EntityType, LoanKind, PlaceAccess};
    let expected_type = f.entity(expected).unwrap().ty;
    let EntityType::Loan {
        kind: LoanKind::Shared,
        target,
    } = expected_type
    else {
        return false;
    };
    let mut reached_expected = false;
    let mut pending = vec![actual];
    let mut visited = std::collections::BTreeSet::new();
    while let Some(value) = pending.pop() {
        if !visited.insert(value) {
            continue;
        }
        let Some(entity) = f.entity(value) else {
            return false;
        };
        if entity.ty != EntityType::Value(target) {
            return false;
        }
        match entity.definition {
            Definition::InstructionResult { instruction, .. } => {
                let Some(instruction) = f.instruction(instruction) else {
                    return false;
                };
                match instruction.operation {
                    Operation::Copy { source } => pending.push(EntityId::Value(source)),
                    Operation::Read {
                        source: PlaceAccess::Loan(source),
                    } => {
                        let source = EntityId::Loan(source);
                        if f.entity(source).is_none_or(|loan| loan.ty != expected_type)
                            || !from_same_producer(f, source, expected)
                        {
                            return false;
                        }
                        reached_expected = true;
                    }
                    _ => return false,
                }
            }
            Definition::BlockParameter { block, index } if Some(block) != f.entry_block() => {
                let predecessors = incoming(f, block);
                if predecessors.is_empty() {
                    return false;
                }
                for (_, edge) in predecessors {
                    let Some(input) = edge.arguments.get(index) else {
                        return false;
                    };
                    pending.push(*input);
                }
            }
            _ => return false,
        }
    }
    reached_expected
}

fn selector_cfg_reaches(f: &crate::ssa::model::Function, start: BlockId, target: BlockId) -> bool {
    let mut visited = std::collections::BTreeSet::new();
    let mut pending = vec![start];
    while let Some(block) = pending.pop() {
        if block == target {
            return true;
        }
        if visited.insert(block) {
            pending.extend(
                f.block(block)
                    .unwrap()
                    .terminator
                    .as_ref()
                    .unwrap()
                    .kind
                    .targets(),
            );
        }
    }
    false
}

fn assert_membership_polarity(
    function: &crate::ssa::model::Function,
    comparison: &crate::ssa::model::Instruction,
    relation: &str,
) {
    let [EntityId::Value(predicate)] = comparison.results.as_slice() else {
        panic!("MapContains produces one boolean predicate");
    };
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &function.blocks[comparison.block.index()]
        .terminator
        .as_ref()
        .expect("comparison block terminates in conditional")
        .kind
    else {
        panic!("MapContains feeds conditional branch");
    };
    assert_eq!(condition, predicate);
    assert_ne!(when_true.target, when_false.target);
    let arm_value = |mut target: BlockId| {
        for _ in &function.blocks {
            let arm = &function.blocks[target.index()];
            let mut constants = arm.instructions.iter().filter_map(|id| {
                match function.instructions[id.index()].operation {
                    Operation::Constant(ScalarConstant::Integer(value)) => Some(value),
                    _ => None,
                }
            });
            if let Some(value) = constants.next() {
                assert!(constants.next().is_none());
                return value;
            }
            let TerminatorKind::Branch(edge) = &arm.terminator.as_ref().expect("arm forwards").kind
            else {
                panic!("arm reaches constant without extra branch");
            };
            target = edge.target;
        }
        panic!("cyclic arm");
    };
    let (expected_true, expected_false) = if relation == "in" { (1, 0) } else { (0, 1) };
    assert_eq!(
        arm_value(when_true.target),
        expected_true,
        "true edge polarity for {relation}"
    );
    assert_eq!(
        arm_value(when_false.target),
        expected_false,
        "false edge polarity for {relation}"
    );
}

#[test]
fn map_field_when_membership_borrows_field_without_moving_owner() {
    for relation in ["in", "!in"] {
        let source = format!(
            r#"package p
class H(val other: Map<String, Int>, val m: Map<String, Int>)
class O(val h: H)
fun f(h: H, k: String): Int = when (k) {{
    {relation} h.m -> 1
    else -> 0
}}
fun g(o: O, k: String): Int = when (k) {{
    {relation} o.h.m -> 1
    else -> 0
}}
"#
        );
        let mut sources = SourceMap::new();
        let (source_id, file) = parsed(&mut sources, "p/main.ko", &source);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", source_id, &file)];
        for name in ["f", "g"] {
            let (program, routed) = lower(&sources, &inputs, name);
            let program = program.expect("map field when membership lowers cleanly");
            crate::ssa::verify::verify_program(&program).expect("map field when SSA verifies");
            let function = program.modules[0]
                .functions
                .iter()
                .find(|f| f.name.starts_with(&format!("koven.p.{name}.d")))
                .unwrap();
            assert!(routed.contains(&function.name));
            assert!(
                function
                    .instructions
                    .iter()
                    .all(|i| !matches!(i.operation, Operation::Drop { .. })),
                "field borrow must not move or drop owner in {name} ({relation})"
            );
            let entry = &function.blocks[function.entry_block().unwrap().index()];
            let [owner_param, key_param] = entry.parameters.as_slice() else {
                panic!("expected owner and key parameters in {name}");
            };
            assert!(
                matches!(owner_param, EntityId::Loan(_)) && matches!(key_param, EntityId::Loan(_))
            );
            let comparisons: Vec<_> = function
                .instructions
                .iter()
                .filter_map(|i| match i.operation {
                    Operation::MapContains { owner, key } => Some((i, owner, key)),
                    _ => None,
                })
                .collect();
            let [(comparison, map_owner, compared_key)] = comparisons.as_slice() else {
                panic!("expected one MapContains in {name} ({relation})");
            };
            assert!(from_same_producer(function, *compared_key, *key_param));
            let EntityId::Loan(map_loan) = *map_owner else {
                panic!("map field must be borrowed as a loan in {name}");
            };
            let crate::ssa::model::Definition::InstructionResult {
                instruction: m_loan_inst,
                ..
            } = function.entity(*map_owner).unwrap().definition
            else {
                panic!("map loan comes from field projection");
            };
            let Operation::SharedHeapFieldLoan {
                base: m_base,
                field: m_field,
            } = function.instructions[m_loan_inst.index()].operation
            else {
                panic!("expected SharedHeapFieldLoan for field m");
            };
            assert_eq!(
                m_field, 1,
                "must project field m (index 1), not sibling other (index 0)"
            );
            let mut expected_ends = vec![map_loan];
            if name == "f" {
                assert!(from_same_producer(
                    function,
                    EntityId::Loan(m_base),
                    *owner_param
                ));
            } else {
                let crate::ssa::model::Definition::InstructionResult {
                    instruction: h_loan_inst,
                    ..
                } = function.entity(EntityId::Loan(m_base)).unwrap().definition
                else {
                    panic!("outer field h must be projected from o");
                };
                let Operation::SharedHeapFieldLoan {
                    base: h_base,
                    field: h_field,
                } = function.instructions[h_loan_inst.index()].operation
                else {
                    panic!("expected SharedHeapFieldLoan for field h");
                };
                assert_eq!(h_field, 0);
                assert!(from_same_producer(
                    function,
                    EntityId::Loan(h_base),
                    *owner_param
                ));
                expected_ends.push(m_base);
            }
            let block = &function.blocks[comparison.block.index()];
            let pos = |id| block.instructions.iter().position(|x| *x == id).unwrap();
            let mut prev_pos = pos(comparison.id);
            for loan in expected_ends {
                let end = function
                    .instructions
                    .iter()
                    .find(|i| i.operation == Operation::BorrowEnd { loan })
                    .expect("field loan ends after comparison");
                assert_eq!(end.block, comparison.block);
                let end_pos = pos(end.id);
                assert!(
                    prev_pos < end_pos,
                    "field BorrowEnd must follow MapContains in reverse order in {name}"
                );
                prev_pos = end_pos;
            }
            assert_membership_polarity(function, comparison, relation);
        }
    }
}

#[test]
fn inout_mutable_map_when_membership_reuses_exclusive_loan() {
    use crate::ssa::model::{EntityType, LoanKind};
    for relation in ["in", "!in"] {
        let source = format!(
            r#"package p
fun f(inout m: MutableMap<String, Int>, k: String): Int = when (k) {{
    {relation} m -> 1
    else -> 0
}}
fun g(inout m: MutableMap<Int, String>, k: Int): Int = when (k) {{
    {relation} m -> 1
    else -> 0
}}
"#
        );
        let mut sources = SourceMap::new();
        let (source_id, file) = parsed(&mut sources, "p/main.ko", &source);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", source_id, &file)];
        for name in ["f", "g"] {
            let (program, routed) = lower(&sources, &inputs, name);
            let program = program.expect("inout MutableMap when membership lowers cleanly");
            crate::ssa::verify::verify_program(&program)
                .expect("inout MutableMap when SSA verifies");
            let function = program.modules[0]
                .functions
                .iter()
                .find(|f| f.name.starts_with(&format!("koven.p.{name}.d")))
                .unwrap();
            assert!(routed.contains(&function.name));
            assert!(
                function
                    .instructions
                    .iter()
                    .all(|i| !matches!(i.operation, Operation::Drop { .. })),
                "inout membership must not drop map owner"
            );
            let entry = &function.blocks[function.entry_block().unwrap().index()];
            let [map_param, key_param] = entry.parameters.as_slice() else {
                panic!("expected map and key parameters in {name}");
            };
            assert!(matches!(
                function.entity(*map_param).unwrap().ty,
                EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    ..
                }
            ));
            let comparisons: Vec<_> = function
                .instructions
                .iter()
                .filter_map(|i| match i.operation {
                    Operation::MapContains { owner, key } => Some((i, owner, key)),
                    _ => None,
                })
                .collect();
            let [(comparison, map_owner, compared_key)] = comparisons.as_slice() else {
                panic!("expected one MapContains in {name} ({relation})");
            };
            assert!(
                from_same_producer(function, *map_owner, *map_param),
                "MapContains must reuse incoming exclusive loan in {name}"
            );
            assert!(
                from_same_producer(function, *compared_key, *key_param)
                    || parameter_through_copy_and_edges(function, *compared_key, *key_param),
                "MapContains must compare the incoming key parameter in {name}"
            );
            assert_membership_polarity(function, comparison, relation);
        }
    }
}
