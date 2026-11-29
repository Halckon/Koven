use crate::test_support::diagnostics::{assert_diagnostic, assert_eq_diagnostic};
use lang_frontend::source::SourceMap;

use crate::ssa::model::{
    BlockId, EntityId, EntityType, Function, LoanKind, Module, Origin, Program,
    SequentialContainerKind, SsaTypeId, SsaTypeKind, TerminatorKind,
};

use super::*;

fn origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("root-exchange.ko", "replace(&root, new)")
        .expect("source");
    Origin::Source(sources.span(source, 0, 7).expect("span"))
}

#[derive(Clone, Copy, Debug)]
enum StorageCase {
    Boolean,
    Char,
    Signed,
    Unsigned,
    Aggregate,
    EmptyAggregate,
    OwnedAggregate,
    Tagged,
    OwnedTagged,
    Heap,
    Shared,
    String,
    NullableHeap,
    NullableShared,
    Array,
    List,
    MutableList,
    ZeroSizedCopy,
    ZeroSizedOwner,
}

const STORAGE_CASES: &[StorageCase] = &[
    StorageCase::Boolean,
    StorageCase::Char,
    StorageCase::Signed,
    StorageCase::Unsigned,
    StorageCase::Aggregate,
    StorageCase::EmptyAggregate,
    StorageCase::OwnedAggregate,
    StorageCase::Tagged,
    StorageCase::OwnedTagged,
    StorageCase::Heap,
    StorageCase::Shared,
    StorageCase::String,
    StorageCase::NullableHeap,
    StorageCase::NullableShared,
    StorageCase::Array,
    StorageCase::List,
    StorageCase::MutableList,
    StorageCase::ZeroSizedCopy,
    StorageCase::ZeroSizedOwner,
];

fn storage_type(module: &mut Module, case: StorageCase) -> SsaTypeId {
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    match case {
        StorageCase::Boolean => module.intern_type(SsaTypeKind::Boolean),
        StorageCase::Char => module.intern_type(SsaTypeKind::Char),
        StorageCase::Signed => integer,
        StorageCase::Unsigned => module.intern_type(SsaTypeKind::Integer {
            bits: 64,
            signed: false,
        }),
        StorageCase::Aggregate => module
            .add_aggregate_type("Pair", vec![integer, integer])
            .expect("aggregate"),
        StorageCase::EmptyAggregate => module
            .add_aggregate_type("Empty", Vec::new())
            .expect("empty aggregate"),
        StorageCase::OwnedAggregate => {
            let string = module.add_string_owner_type();
            module
                .add_aggregate_type("OwnedPair", vec![string, integer])
                .expect("owned aggregate")
        }
        StorageCase::Tagged | StorageCase::OwnedTagged => {
            let payload = if matches!(case, StorageCase::OwnedTagged) {
                module.add_string_owner_type()
            } else {
                integer
            };
            let present = module
                .add_aggregate_type("Present", vec![payload])
                .expect("present payload");
            let absent = module
                .add_aggregate_type("Absent", Vec::new())
                .expect("absent payload");
            module
                .add_tagged_union_type("State", vec![absent, present])
                .expect("tagged union")
        }
        StorageCase::Heap | StorageCase::NullableHeap => {
            let payload = module
                .add_aggregate_type("Heap.payload", vec![integer])
                .expect("heap payload");
            let owner = module.declare_heap_owner("Heap").expect("heap owner");
            module
                .define_heap_owner(owner, payload)
                .expect("heap definition");
            if matches!(case, StorageCase::NullableHeap) {
                module
                    .add_nullable_handle_type(owner)
                    .expect("nullable heap")
            } else {
                owner
            }
        }
        StorageCase::Shared | StorageCase::NullableShared => {
            let owner = module.declare_shared_owner("Shared").expect("shared owner");
            module
                .define_shared_owner(owner, integer)
                .expect("shared definition");
            if matches!(case, StorageCase::NullableShared) {
                module
                    .add_nullable_handle_type(owner)
                    .expect("nullable shared")
            } else {
                owner
            }
        }
        StorageCase::String => module.add_string_owner_type(),
        StorageCase::Array | StorageCase::List | StorageCase::MutableList => {
            let kind = match case {
                StorageCase::Array => SequentialContainerKind::Array,
                StorageCase::List => SequentialContainerKind::List,
                _ => SequentialContainerKind::MutableList,
            };
            module
                .add_sequential_container_type(kind, integer)
                .expect("container")
        }
        StorageCase::ZeroSizedCopy | StorageCase::ZeroSizedOwner => {
            module.intern_type(SsaTypeKind::ZeroSized {
                name: "Token".to_owned(),
                ownership: if matches!(case, StorageCase::ZeroSizedOwner) {
                    Ownership::MoveOnly
                } else {
                    Ownership::Copyable
                },
            })
        }
    }
}

fn append(
    function: &mut Function,
    block: BlockId,
    operation: Operation,
    results: Vec<EntityType>,
    origin: &Origin,
) -> Vec<EntityId> {
    function
        .append_instruction(block, operation, results, origin.clone())
        .expect("instruction")
        .1
}

fn root_loan(
    function: &mut Function,
    block: BlockId,
    owner: ValueId,
    ty: SsaTypeId,
    origin: &Origin,
) -> (PlaceId, LoanId) {
    let EntityId::Place(place) = append(
        function,
        block,
        Operation::RootPlace { owner },
        vec![EntityType::Place(ty)],
        origin,
    )[0] else {
        panic!("expected root place");
    };
    let EntityId::Loan(loan) = append(
        function,
        block,
        Operation::BorrowBegin {
            place,
            kind: LoanKind::Exclusive,
        },
        vec![EntityType::Loan {
            kind: LoanKind::Exclusive,
            target: ty,
        }],
        origin,
    )[0] else {
        panic!("expected exclusive loan");
    };
    (place, loan)
}

fn value(entity: EntityId) -> ValueId {
    let EntityId::Value(value) = entity else {
        panic!("expected value");
    };
    value
}

struct Fixture {
    program: Program,
    inputs: [ValueId; 2],
    places: Vec<PlaceId>,
    loans: Vec<LoanId>,
    results: [ValueId; 2],
}

fn fixture(case: StorageCase, swap: bool) -> Fixture {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("root_exchange");
    let module = program.module_mut(module_id).expect("module");
    let ty = storage_type(module, case);
    let pair = module
        .add_aggregate_type("Results", vec![ty, ty])
        .expect("results");
    let id = module
        .add_function("exchange", vec![pair], origin.clone())
        .expect("function");
    let function = module.function_mut(id).expect("function");
    let entry = function
        .add_block(vec![EntityType::Value(ty); 2], origin.clone())
        .expect("entry");
    let parameters = &function.block(entry).expect("entry").parameters;
    let inputs = [value(parameters[0]), value(parameters[1])];
    let (place, loan) = root_loan(function, entry, inputs[0], ty, &origin);
    let mut places = vec![place];
    let mut loans = vec![loan];
    let operation = if swap {
        let (place, loan) = root_loan(function, entry, inputs[1], ty, &origin);
        places.push(place);
        loans.push(loan);
        Operation::RootSwap {
            owners: inputs,
            loans: [loans[0], loans[1]],
        }
    } else {
        Operation::RootReplace {
            owner: inputs[0],
            loan,
            replacement: inputs[1],
        }
    };
    let outputs = append(
        function,
        entry,
        operation,
        vec![EntityType::Value(ty); 2],
        &origin,
    );
    let results = [value(outputs[0]), value(outputs[1])];
    let returned = value(
        append(
            function,
            entry,
            Operation::AggregateConstruct {
                aggregate: pair,
                fields: results.to_vec(),
            },
            vec![EntityType::Value(pair)],
            &origin,
        )[0],
    );
    function
        .set_terminator(
            entry,
            TerminatorKind::Return {
                values: vec![returned],
            },
            origin,
        )
        .expect("return");
    Fixture {
        program,
        inputs,
        places,
        loans,
        results,
    }
}

fn function_body(ir: &str) -> &str {
    ir.split("@f0.exchange(")
        .nth(1)
        .expect("exchange function")
        .split_once('{')
        .expect("function body")
        .1
        .split_once("\n}")
        .expect("end of body")
        .0
}

#[test]
fn root_replace_moves_all_native_storage_without_runtime_calls() {
    for &case in STORAGE_CASES {
        let fixture = fixture(case, false);
        let ir = render_verified_program(&fixture.program, None)
            .unwrap_or_else(|error| panic!("{case:?}: {error:?}"));
        let body = function_body(&ir);
        let memory: Vec<_> = body
            .lines()
            .filter(|line| line.contains("load ") || line.contains("store "))
            .collect();
        assert_eq_diagnostic!(memory.len(), 3, "{case:?}: {body}");
        assert_diagnostic!(memory[0].contains("store "), "{case:?}: {body}");
        assert_diagnostic!(
            memory[1].contains(&format!("%v{} = load ", fixture.results[1].index())),
            "{case:?}: {body}"
        );
        assert_diagnostic!(
            memory[1].contains(&format!("ptr %p{}", fixture.places[0].index())),
            "{case:?}: {body}"
        );
        assert_diagnostic!(
            memory[2].contains(&format!(
                "%v{}, ptr %p{}",
                fixture.inputs[1].index(),
                fixture.places[0].index()
            )),
            "{case:?}: {body}"
        );
        assert_diagnostic!(
            body.contains(&format!("%v{}, 0", fixture.inputs[1].index())),
            "new root must be replacement: {case:?}: {body}"
        );
        assert_diagnostic!(
            body.contains(&format!("%v{}, 1", fixture.results[1].index())),
            "detached old must come from load: {case:?}: {body}"
        );
        assert_diagnostic!(
            !body.contains("call "),
            "exchange must not drop, clone, retain or allocate: {case:?}: {body}"
        );
    }
}

#[test]
fn root_swap_loads_both_roots_before_either_store() {
    for &case in STORAGE_CASES {
        let fixture = fixture(case, true);
        let ir = render_verified_program(&fixture.program, None)
            .unwrap_or_else(|error| panic!("{case:?}: {error:?}"));
        let body = function_body(&ir);
        let memory: Vec<_> = body
            .lines()
            .filter(|line| line.contains("load ") || line.contains("store "))
            .collect();
        assert_eq_diagnostic!(memory.len(), 6, "{case:?}: {body}");
        for line in &memory[..2] {
            assert_diagnostic!(line.contains("store "), "{case:?}: {body}");
        }
        for (position, result) in [fixture.results[1], fixture.results[0]].iter().enumerate() {
            assert_diagnostic!(
                memory[position + 2].contains(&format!("%v{} = load ", result.index())),
                "{case:?}: {body}"
            );
            assert_diagnostic!(
                memory[position + 2]
                    .contains(&format!("ptr %p{}", fixture.places[position].index())),
                "{case:?}: {body}"
            );
        }
        for (position, result) in fixture.results.iter().enumerate() {
            assert_diagnostic!(
                memory[position + 4].contains(&format!(
                    "%v{}, ptr %p{}",
                    result.index(),
                    fixture.places[position].index()
                )),
                "{case:?}: {body}"
            );
            assert_diagnostic!(
                body.contains(&format!("%v{}, {position}", result.index())),
                "result must match replacement: {case:?}: {body}"
            );
        }
        assert_diagnostic!(
            !body.contains("call "),
            "exchange must not drop, clone, retain or allocate: {case:?}: {body}"
        );
    }
}

#[test]
fn root_exchange_consumes_pointer_and_zero_sized_loan_maps() {
    for swap in [false, true] {
        let fixture = fixture(StorageCase::ZeroSizedOwner, swap);
        let module = &fixture.program.modules[0];
        let context = Context::create();
        let llvm = context.create_module("loan_maps");
        let (_, machine) = super::super::native_target_machine().expect("native target");
        let mut module_lowerer = ModuleLowerer::new(
            &context,
            &llvm,
            module,
            &machine.get_target_data(),
            None,
            None,
        )
        .expect("module lowerer");
        module_lowerer
            .declare_functions()
            .expect("function declarations");
        let function = &module.functions[0];
        let declaration = &module_lowerer.functions[&function.id];
        let dependencies = FunctionDependencies {
            type_map: &module_lowerer.type_map,
            runtime: &module_lowerer.runtime,
            functions: &module_lowerer.functions,
            debug: None,
        };
        let mut lowerer =
            FunctionLowerer::new(&context, &llvm, module, function, declaration, dependencies);
        lowerer.create_blocks_and_parameters().expect("blocks");
        lowerer
            .builder
            .position_at_end(lowerer.block(function.blocks[0].id).expect("entry"));
        for id in &function.blocks[0].instructions {
            let instruction = function.instruction(*id).expect("instruction");
            if matches!(
                instruction.operation,
                Operation::RootReplace { .. } | Operation::RootSwap { .. }
            ) {
                for (&loan, &owner) in fixture.loans.iter().zip(&fixture.inputs) {
                    lowerer
                        .zero_sized_loans
                        .insert(loan, lowerer.value(owner).expect("owner"));
                }
            }
            lowerer
                .lower_instruction(instruction)
                .expect("instruction lowering");
        }
        assert!(
            lowerer.loans.is_empty(),
            "exchange consumed every pointer loan"
        );
        assert!(
            lowerer.zero_sized_loans.is_empty(),
            "exchange consumed every zero-sized loan"
        );
        lowerer
            .lower_terminator(
                &function.blocks[0]
                    .terminator
                    .as_ref()
                    .expect("terminator")
                    .kind,
            )
            .expect("return lowering");
        llvm.verify().expect("valid LLVM");
    }
}

#[test]
fn root_exchange_unit_locals_use_zero_sized_storage_and_keep_void_function_abi() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("unit_roots");
    let module = program.module_mut(module_id).expect("module");
    let unit = module.intern_type(SsaTypeKind::Unit);
    let id = module
        .add_function("exchange", Vec::new(), origin.clone())
        .expect("function");
    let function = module.function_mut(id).expect("function");
    let entry = function
        .add_block(Vec::new(), origin.clone())
        .expect("entry");
    let mut constants = Vec::new();
    for _ in 0..2 {
        constants.push(value(
            append(
                function,
                entry,
                Operation::Constant(ScalarConstant::Unit),
                vec![EntityType::Value(unit)],
                &origin,
            )[0],
        ));
    }
    let (_, loan) = root_loan(function, entry, constants[0], unit, &origin);
    let outputs = append(
        function,
        entry,
        Operation::RootReplace {
            owner: constants[0],
            loan,
            replacement: constants[1],
        },
        vec![EntityType::Value(unit); 2],
        &origin,
    );
    let copied = value(
        append(
            function,
            entry,
            Operation::Copy {
                source: value(outputs[0]),
            },
            vec![EntityType::Value(unit)],
            &origin,
        )[0],
    );
    let (_, loan) = root_loan(function, entry, copied, unit, &origin);
    let read = append(
        function,
        entry,
        Operation::Read {
            source: PlaceAccess::Loan(loan),
        },
        vec![EntityType::Value(unit)],
        &origin,
    )[0];
    append(
        function,
        entry,
        Operation::BorrowEnd { loan },
        Vec::new(),
        &origin,
    );
    let join = function
        .add_block(vec![EntityType::Value(unit); 2], origin.clone())
        .expect("join");
    function
        .set_terminator(
            entry,
            TerminatorKind::Branch(Edge {
                target: join,
                arguments: vec![read, outputs[1]],
            }),
            origin.clone(),
        )
        .expect("branch");
    let parameters = &function.block(join).expect("join").parameters;
    let owners = [value(parameters[0]), value(parameters[1])];
    let (_, first) = root_loan(function, join, owners[0], unit, &origin);
    let (_, second) = root_loan(function, join, owners[1], unit, &origin);
    append(
        function,
        join,
        Operation::RootSwap {
            owners,
            loans: [first, second],
        },
        vec![EntityType::Value(unit); 2],
        &origin,
    );
    function
        .set_terminator(join, TerminatorKind::Return { values: Vec::new() }, origin)
        .expect("return");

    let ir = render_verified_program(&program, None).expect("Unit root exchange");
    assert_diagnostic!(ir.contains("define internal void @f0.exchange()"), "{ir}");
    let body = function_body(&ir);
    assert_eq_diagnostic!(body.matches("alloca {}").count(), 4, "{body}");
    assert_eq_diagnostic!(body.matches("load {}, ptr").count(), 4, "{body}");
    assert_eq_diagnostic!(body.matches("phi {}").count(), 2, "{body}");
    assert_diagnostic!(body.contains("ret void"), "{body}");
    assert_diagnostic!(!body.contains("call "), "{body}");
}

#[test]
fn field_exchange_moves_all_native_storage_without_drop_or_runtime_calls() {
    for &case in STORAGE_CASES {
        for across_cfg in [false, true] {
            let origin = origin();
            let mut program = Program::default();
            let module_id = program.add_module("field_exchange");
            let module = program.module_mut(module_id).unwrap();
            let ty = storage_type(module, case);
            let payload = module
                .add_aggregate_type("Parent.payload", vec![ty, ty])
                .unwrap();
            let parent = module.declare_heap_owner("Parent").unwrap();
            module.define_heap_owner(parent, payload).unwrap();
            let returned = module
                .add_aggregate_type("Result", vec![parent, ty])
                .unwrap();
            let id = module
                .add_function("exchange", vec![returned], origin.clone())
                .unwrap();
            let function = module.function_mut(id).unwrap();
            let entry = function
                .add_block(
                    vec![EntityType::Value(parent), EntityType::Value(ty)],
                    origin.clone(),
                )
                .unwrap();
            let args = function.block(entry).unwrap().parameters.clone();
            let owner = value(args[0]);
            let replacement = value(args[1]);
            let EntityId::Place(payload_place) = append(
                function,
                entry,
                Operation::HeapPayloadPlace { owner },
                vec![EntityType::Place(payload)],
                &origin,
            )[0] else {
                panic!("payload")
            };
            let EntityId::Place(field_place) = append(
                function,
                entry,
                Operation::FieldPlace {
                    base: payload_place,
                    field: 1,
                },
                vec![EntityType::Place(ty)],
                &origin,
            )[0] else {
                panic!("field")
            };
            let EntityId::Loan(loan) = append(
                function,
                entry,
                Operation::BorrowBegin {
                    place: field_place,
                    kind: LoanKind::Exclusive,
                },
                vec![EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: ty,
                }],
                &origin,
            )[0] else {
                panic!("loan")
            };
            let (entry, owner, loan, replacement) = if across_cfg {
                let next = function
                    .add_block(
                        vec![
                            EntityType::Value(parent),
                            EntityType::Loan {
                                kind: LoanKind::Exclusive,
                                target: ty,
                            },
                            EntityType::Value(ty),
                        ],
                        origin.clone(),
                    )
                    .unwrap();
                function
                    .set_terminator(
                        entry,
                        TerminatorKind::Branch(Edge {
                            target: next,
                            arguments: vec![
                                EntityId::Value(owner),
                                EntityId::Loan(loan),
                                EntityId::Value(replacement),
                            ],
                        }),
                        origin.clone(),
                    )
                    .unwrap();
                let args = &function.block(next).unwrap().parameters;
                let EntityId::Loan(loan) = args[1] else {
                    panic!("transported loan")
                };
                (next, value(args[0]), loan, value(args[2]))
            } else {
                (entry, owner, loan, replacement)
            };
            let old = value(
                append(
                    function,
                    entry,
                    Operation::HeapFieldExchange {
                        owner,
                        field: 1,
                        loan,
                        replacement,
                    },
                    vec![EntityType::Value(ty)],
                    &origin,
                )[0],
            );
            let result = value(
                append(
                    function,
                    entry,
                    Operation::AggregateConstruct {
                        aggregate: returned,
                        fields: vec![owner, old],
                    },
                    vec![EntityType::Value(returned)],
                    &origin,
                )[0],
            );
            function
                .set_terminator(
                    entry,
                    TerminatorKind::Return {
                        values: vec![result],
                    },
                    origin,
                )
                .unwrap();
            let ir = render_verified_program(&program, None)
                .unwrap_or_else(|error| panic!("{case:?}: {error:?}"));
            let body = function_body(&ir);
            let memory = body
                .lines()
                .filter(|line| line.contains("load ") || line.contains("store "))
                .collect::<Vec<_>>();
            assert_eq_diagnostic!(memory.len(), 2, "{case:?}: {body}");
            assert_diagnostic!(
                memory[0].contains(&format!("%v{} = load ", old.index())),
                "{case:?}: {body}"
            );
            assert_diagnostic!(
                memory[1].contains(&format!("%v{}, ptr ", replacement.index(),)),
                "{case:?}: {body}"
            );
            assert_diagnostic!(!body.contains("call "), "{case:?}: {body}");
            assert_diagnostic!(!body.contains("atomic"), "{case:?}: {body}");
            assert_diagnostic!(!body.contains("alloca"), "{case:?}: {body}");
            assert_eq_diagnostic!(body.contains("phi ptr"), across_cfg, "{case:?}: {body}");
        }
    }
}

#[test]
fn internal_abi_plan_keeps_direct_entry_and_call_result_in_sync() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("internal_abi_plan");
    let module = program.module_mut(module_id).expect("module");
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let sink = module
        .add_function("sink", vec![], origin.clone())
        .expect("sink");
    let identity = module
        .add_function("identity", vec![int], origin.clone())
        .expect("identity");
    let caller = module
        .add_function("caller", vec![int], origin.clone())
        .expect("caller");

    for id in [sink, identity, caller] {
        let function = module.function_mut(id).expect("function");
        let entry = function
            .add_block(vec![EntityType::Value(int)], origin.clone())
            .expect("entry");
        let input = function.block(entry).expect("entry").parameters[0];
        let values = if id == sink {
            vec![]
        } else if id == identity {
            vec![value(input)]
        } else {
            append(
                function,
                entry,
                Operation::DirectCall {
                    callee: sink,
                    receiver: None,
                    arguments: vec![input],
                },
                vec![],
                &origin,
            );
            let result = append(
                function,
                entry,
                Operation::DirectCall {
                    callee: identity,
                    receiver: None,
                    arguments: vec![input],
                },
                vec![EntityType::Value(int)],
                &origin,
            );
            vec![value(result[0])]
        };
        function
            .set_terminator(entry, TerminatorKind::Return { values }, origin.clone())
            .expect("return");
    }

    let ir = render_verified_program(&program, None).expect("verified LLVM");
    for needle in [
        "define internal void @f0.sink(i32 %v0)",
        "define internal i32 @f1.identity(i32 %v0)",
        "define internal i32 @f2.caller(i32 %v0)",
        "call void @f0.sink(i32 %v0)",
        "%v1 = call i32 @f1.identity(i32 %v0)",
        "ret i32 %v1",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing {needle}: {ir}");
    }
}

#[test]
fn koven_native_boundary_materializes_a_mixed_parameter_and_borrow_result() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("mixed_abi");
    let module = program.module_mut(module_id).expect("module");
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let string = module.intern_type(SsaTypeKind::StringOwner);
    let shared = EntityType::Loan {
        kind: LoanKind::Shared,
        target: string,
    };
    let parameters = vec![EntityType::Value(int), shared];
    let view = module
        .add_function("view", vec![string], origin.clone())
        .expect("view");
    let function = module.function_mut(view).expect("view");
    function.borrow_return = Some(1);
    let entry = function
        .add_block(parameters.clone(), origin.clone())
        .expect("entry");
    let EntityId::Loan(loan) = function.blocks[0].parameters[1] else {
        panic!("shared input");
    };
    function
        .set_terminator(entry, TerminatorKind::BorrowReturn { loan }, origin.clone())
        .expect("return");

    let caller = module
        .add_function("caller", vec![], origin.clone())
        .expect("caller");
    let function = module.function_mut(caller).expect("caller");
    let entry = function
        .add_block(parameters, origin.clone())
        .expect("entry");
    let arguments = function.blocks[0].parameters.clone();
    let EntityId::Loan(source) = arguments[1] else {
        panic!("shared input");
    };
    let EntityId::Loan(result) = append(
        function,
        entry,
        Operation::BorrowCall {
            callee: view,
            arguments,
            source,
        },
        vec![shared],
        &origin,
    )[0] else {
        panic!("borrow result");
    };
    append(
        function,
        entry,
        Operation::BorrowEnd { loan: result },
        vec![],
        &origin,
    );
    function
        .set_terminator(entry, TerminatorKind::Return { values: vec![] }, origin)
        .expect("return");

    let ir = render_verified_program(&program, None).expect("verified mixed ABI LLVM");
    for needle in [
        "define internal ptr @f0.view(i32 %v0, ptr %l0)",
        "ret ptr %l0",
        "define internal void @f1.caller(i32 %v0, ptr %l0)",
        "call ptr @f0.view(i32 %v0, ptr %l0)",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing {needle}: {ir}");
    }
}

#[test]
fn callsite_plan_does_not_conflate_identical_pointer_signatures_with_distinct_sources() {
    use crate::abi::{CallAbiError, CallSitePlan, FnAbiPlan};

    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("borrow_source_abi");
    let module = program.module_mut(module_id).expect("module");
    let string = module.intern_type(SsaTypeKind::StringOwner);
    let shared = EntityType::Loan {
        kind: LoanKind::Shared,
        target: string,
    };
    let mut views = Vec::new();
    for (index, name) in ["first", "second"].into_iter().enumerate() {
        let view = module
            .add_function(name, vec![string], origin.clone())
            .expect("view");
        let function = module.function_mut(view).expect("view");
        function.borrow_return = Some(index);
        let entry = function
            .add_block(vec![shared; 2], origin.clone())
            .expect("entry");
        let EntityId::Loan(loan) = function.blocks[0].parameters[index] else {
            panic!("borrow formal");
        };
        function
            .set_terminator(entry, TerminatorKind::BorrowReturn { loan }, origin.clone())
            .expect("return");
        views.push(view);
    }
    let caller = module
        .add_function("caller", vec![], origin.clone())
        .expect("caller");
    let function = module.function_mut(caller).expect("caller");
    let entry = function
        .add_block(vec![shared; 2], origin.clone())
        .expect("entry");
    let arguments = function.blocks[0].parameters.clone();
    let [EntityId::Loan(first), EntityId::Loan(second)] = arguments.as_slice() else {
        panic!("source loans");
    };
    for (&callee, &source) in views.iter().zip([first, second]) {
        let EntityId::Loan(result) = append(
            function,
            entry,
            Operation::BorrowCall {
                callee,
                arguments: arguments.clone(),
                source,
            },
            vec![shared],
            &origin,
        )[0] else {
            panic!("loan result");
        };
        append(
            function,
            entry,
            Operation::BorrowEnd { loan: result },
            vec![],
            &origin,
        );
    }
    function
        .set_terminator(entry, TerminatorKind::Return { values: vec![] }, origin)
        .expect("return");

    let second_plan = FnAbiPlan::koven_native(module, module.function(views[1]).expect("second"))
        .ok()
        .expect("boundary");
    let EntityId::Loan(second_result) =
        module.function(caller).expect("caller").instructions[2].results[0]
    else {
        panic!("second actual result");
    };
    assert_diagnostic!(
        matches!(
            CallSitePlan::borrow(&second_plan, &arguments, *first, second_result),
            Err(CallAbiError::BorrowSource)
        ),
        "same physical pointer type is not a proof of source"
    );

    let ir = render_verified_program(&program, None).expect("verified borrow-source LLVM");
    for needle in [
        "define internal ptr @f0.first(ptr %l0, ptr %l1)",
        "define internal ptr @f1.second(ptr %l0, ptr %l1)",
        "call ptr @f0.first(ptr %l0, ptr %l1)",
        "call ptr @f1.second(ptr %l0, ptr %l1)",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing {needle}: {ir}");
    }
    for (name, source) in [("f0.first", "%l0"), ("f1.second", "%l1")] {
        let body = ir
            .split_once(&format!("@{name}("))
            .and_then(|(_, tail)| tail.split_once("\n}"))
            .expect("view body")
            .0;
        assert_diagnostic!(
            body.contains(&format!("ret ptr {source}")),
            "{name}: {body}"
        );
    }
}

#[test]
fn range_carrier_boundary_keeps_inline_return_and_exact_protecting_source() {
    use crate::abi::{CallAbiError, CallSitePlan, FnAbiPlan};
    use crate::ssa::model::ScalarConstant;

    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("range_abi");
    let module = program.module_mut(module_id).expect("module");
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let list = module
        .add_sequential_container_type(SequentialContainerKind::List, int)
        .expect("list");
    let range = module.intern_type(SsaTypeKind::RangeView { source: list });
    let shared = EntityType::Loan {
        kind: LoanKind::Shared,
        target: list,
    };
    let carrier = module
        .add_function("carrier", vec![range], origin.clone())
        .expect("carrier");
    let forward = module
        .add_function("forward", vec![range], origin.clone())
        .expect("forward");
    for role in [carrier, forward] {
        let function = module.function_mut(role).expect("function");
        function.carrier_return = Some(1);
        let entry = function
            .add_block(vec![shared; 2], origin.clone())
            .expect("entry");
        let arguments = function.blocks[0].parameters.clone();
        let EntityId::Loan(source) = arguments[1] else {
            panic!("source loan")
        };
        let operation = if role == carrier {
            let bound = value(
                append(
                    function,
                    entry,
                    Operation::Constant(ScalarConstant::Integer(0)),
                    vec![EntityType::Value(int)],
                    &origin,
                )[0],
            );
            Operation::RangeConstruct {
                view: range,
                source,
                begin: bound,
                end: bound,
            }
        } else {
            Operation::RangeCall {
                callee: carrier,
                arguments,
                source,
            }
        };
        let results = append(
            function,
            entry,
            operation,
            vec![EntityType::Value(range), shared],
            &origin,
        );
        let [EntityId::Value(view), EntityId::Loan(source)] = results.as_slice() else {
            panic!("range and protecting result loan");
        };
        function
            .set_terminator(
                entry,
                TerminatorKind::RangeReturn {
                    view: *view,
                    source: *source,
                },
                origin.clone(),
            )
            .expect("return");
    }
    let plan = FnAbiPlan::koven_native(module, module.function(carrier).expect("carrier"))
        .ok()
        .expect("ABI");
    let call = &module.function(forward).expect("forward").instructions[0];
    let Operation::RangeCall { arguments, .. } = &call.operation else {
        panic!("range call")
    };
    let EntityId::Loan(wrong_source) = arguments[0] else {
        panic!("alternative loan")
    };
    let view = value(call.results[0]);
    assert_diagnostic!(
        matches!(
            CallSitePlan::range(&plan, arguments, wrong_source, view),
            Err(CallAbiError::BorrowSource)
        ),
        "identical pointer slot cannot replace the range source"
    );
    assert_diagnostic!(
        plan.bind_return(&TerminatorKind::Return { values: vec![view] })
            .is_none(),
        "raw Value return cannot replace the carrier return"
    );

    let ir = render_verified_program(&program, None).expect("verified carrier/forward LLVM");
    let (signature, forward_body) = ir
        .lines()
        .find_map(|line| {
            line.strip_prefix("define internal ")?
                .split_once(" @f1.forward(")
        })
        .expect("forward declaration");
    assert_diagnostic!(
        signature.starts_with('%') || signature.starts_with('{'),
        "expected inline struct, not ptr: {signature}"
    );
    assert_diagnostic!(
        forward_body.starts_with("ptr %l0, ptr %l1)"),
        "{forward_body}"
    );
    for needle in [
        format!("define internal {signature} @f0.carrier(ptr %l0, ptr %l1)"),
        format!("call {signature} @f0.carrier(ptr %l0, ptr %l1)"),
        format!("ret {signature} %v{}", view.index()),
    ] {
        assert_diagnostic!(ir.contains(&needle), "missing {needle}: {ir}");
    }
}
