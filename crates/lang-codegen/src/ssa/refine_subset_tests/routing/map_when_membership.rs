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
                let map_ty = function.entity(*owner).unwrap().ty.semantic_type();
                assert!(
                    matches!(module.type_kind(map_ty),Some(SsaTypeKind::MapContainer{key,..}) if *key==key_ty)
                );
                let inner = module
                    .nullable_int_map_key_payload(key_ty)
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
                    assert_ne!(
                        Some(call.block),
                        function.entry_block(),
                        "earlier null arm must branch before receiver evaluation"
                    );
                }
            }
        }
    }
}
