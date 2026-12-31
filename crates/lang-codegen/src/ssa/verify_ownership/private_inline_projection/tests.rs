//! Synthetic actual typed SSA exercises only; the ordinary Refine emitter remains closed.
use super::*;
use crate::ssa::{
    model::{ModuleId, Origin, Program, TypeOrigin},
    unit_lower_test_support::{analyze, declaration, parsed},
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
};

struct Fixture {
    program: Program,
    module: ModuleId,
    function: FunctionId,
    child: LoanId,
    alternate: Option<LoanId>,
    alternate_callee: FunctionId,
    alternate_owner: Option<ValueId>,
    receipt: PrivateInlineReceipt,
    wrong_declaration: lang_frontend::name_resolution::DeclarationId,
    wrong_field: lang_frontend::name_resolution::UnitSymbolId,
    wrong_call: lang_frontend::type_checking::UnitExpressionId,
}

fn synthetic_fixture(element: bool, direct: bool) -> Fixture {
    synthetic_fixture_kind(element, direct, false)
}

fn synthetic_fixture_kind(element: bool, direct: bool, local: bool) -> Fixture {
    // Derive source identities from real validated names and types. These are
    // separate from the manually emitted physical operation. This is NOT yet
    // the production source-to-slot translation.
    let body = if local {
        assert!(element && !direct);
        r#"fun f(own i: Int, own n: Int) { val a = mutableListOf(V(mutableListOf(1), R(8))); val b = mutableListOf(V(mutableListOf(7), R(9))); a[i].xs.add(n); println("${a.size}"); println("${b.size}") }"#
    } else {
        match (element, direct) {
            (false, false) => "fun f(inout a: V) { a.xs.add(2) }",
            (false, true) => "fun f(inout a: V) { push(&a.xs, 2) }",
            (true, false) => "fun f(inout a: MutableList<V>) { a[0].xs.add(2) }",
            (true, true) => "fun f(inout a: MutableList<V>) { push(&a[0].xs, 2) }",
        }
    };
    let source = format!(
        "package p\nclass R(var n: Int) {{ deinit() {{ println(\"dR\") }} }}\n         value class V(var xs: MutableList<Int>, var r: R)\n         fun push(inout xs: MutableList<Int>, own n: Int): Unit {{ xs.add(n) }}\n{body}"
    );
    let mut sources = SourceMap::new();
    let (id, file) = parsed(&mut sources, "p/main.ko", &source);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
    let (ne, te) = standard_environments();
    let (names, typed, _owned) = analyze(&sources, &inputs, &ne, &te);
    let decl = declaration(&names, "p", "V");
    let nominal = typed
        .types()
        .signatures()
        .declaration(decl)
        .unwrap()
        .nominal()
        .unwrap();
    let field = &nominal.fields()[0];
    let nominal_span = names.names().index().declarations()[decl.index()].name_span();
    let nodes = file.ast().expressions();
    let call_text = if local {
        "a[i].xs.add(n)"
    } else {
        match (element, direct) {
            (false, false) => "a.xs.add(2)",
            (false, true) => "push(&a.xs, 2)",
            (true, false) => "a[0].xs.add(2)",
            (true, true) => "push(&a[0].xs, 2)",
        }
    };
    let (source_call, operand) = if direct {
        let call = typed
            .types()
            .calls()
            .iter()
            .find(|call| {
                sources
                    .slice(nodes.get(call.expression().expression()).unwrap().span())
                    .unwrap()
                    == call_text
            })
            .unwrap();
        (
            call.expression(),
            lang_frontend::type_checking::UnitExpressionId::new(
                call.expression().source_unit(),
                call.source_arguments(&file).unwrap()[0].value,
            ),
        )
    } else {
        let append = typed
            .types()
            .container_appends()
            .iter()
            .find(|append| sources.slice(append.span()).unwrap() == call_text)
            .unwrap();
        (append.expression(), append.receiver())
    };
    let view = lang_frontend::ownership_checking::owned_compilation_unit_view(
        &sources, &inputs, &names, &te, &typed, &_owned,
    )
    .unwrap();
    let mut source_identity =
        crate::ssa::refine::inline_projection_authority::freeze_source_identity(
            &view,
            source_call,
            operand,
        )
        .expect("validated source identity before SSA");
    let wrong_declaration = declaration(&names, "p", "R");
    let wrong_field = nominal.fields()[1].symbol();
    let wrong_call = typed
        .types()
        .container_appends()
        .iter()
        .find(|append| append.expression() != source_call)
        .unwrap()
        .expression();
    let push_decl = declaration(&names, "p", "push");
    let push_span = names.names().index().declarations()[push_decl.index()].name_span();
    let projection_span = nodes.get(operand.expression()).unwrap().span();
    let call_span = nodes.get(source_call.expression()).unwrap().span();
    assert_eq!(
        typed.types().aggregate_projection(operand).unwrap().field(),
        field.symbol()
    );
    #[cfg(feature = "loan-observation-test-support")]
    {
        use lang_frontend::{
            name_resolution::UnitReferenceTarget,
            ownership_checking::{Vpl01Site, legacy_ownership_eq, observe_vpl01_private},
            type_checking::UnitAggregateProjectionReceiver,
        };
        let projection = typed.types().aggregate_projection(operand).unwrap();
        let UnitAggregateProjectionReceiver::Expression(parent) = projection.receiver() else {
            panic!("written parent")
        };
        let (root_expr, index) = if element {
            let descriptor = typed.types().element_place(parent).unwrap();
            (descriptor.receiver(), Some(descriptor.index()))
        } else {
            (parent, None)
        };
        let root_span = nodes.get(root_expr.expression()).unwrap().span();
        let [reference] = names
            .names()
            .references_at(root_expr.source_unit(), root_span)
        else {
            panic!("one root reference")
        };
        let UnitReferenceTarget::Symbol(root) = reference.target() else {
            panic!("named root")
        };
        let site = Vpl01Site {
            source: id,
            call: source_call,
            operand,
            parent,
            index,
            root: *root,
            declaration: decl,
            field: field.symbol(),
        };
        let (product, observations) =
            observe_vpl01_private(&sources, &inputs, &names, &te, &typed, &[site]).unwrap();
        assert!(legacy_ownership_eq(_owned.ownership(), &product));
        let [observed] = observations.as_slice() else {
            panic!("actual bounded source pending receipt {observations:?}")
        };
        assert_eq!(observed.site, site);
        assert_eq!(observed.end, call_span);
        assert_eq!(observed.receiver, !direct);
    }
    let origin = Origin::Source(call_span);

    let mut program = Program::default();
    let module_id = program.add_module("p");
    let module = program.module_mut(module_id).unwrap();
    let i32_type = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let list_type = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::MutableList,
        element: i32_type,
    });
    let payload = module
        .add_aggregate_type("R.payload", vec![i32_type])
        .unwrap();
    let resource = module.declare_heap_owner("R").unwrap();
    module.define_heap_owner(resource, payload).unwrap();
    let receiver = EntityType::Loan {
        kind: LoanKind::Shared,
        target: resource,
    };
    let deinit = module
        .add_instance_function("R.deinit", receiver, vec![], origin.clone())
        .unwrap();
    let body = module.function_mut(deinit).unwrap();
    let entry = body.add_block(vec![receiver], origin.clone()).unwrap();
    body.set_terminator(
        entry,
        TerminatorKind::Return { values: vec![] },
        origin.clone(),
    )
    .unwrap();
    module.set_deinit(resource, deinit).unwrap();
    let owner_type = module
        .add_aggregate_type("V", vec![list_type, resource])
        .unwrap();
    module.set_type_origin(
        owner_type,
        TypeOrigin {
            primary: nominal_span,
            declaration: nominal_span,
        },
    );
    let owner_list = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::MutableList,
        element: owner_type,
    });
    let exclusive = |target| EntityType::Loan {
        kind: LoanKind::Exclusive,
        target,
    };
    let callee = module
        .add_function("push", vec![], Origin::Source(push_span))
        .unwrap();
    let push = module.function_mut(callee).unwrap();
    let block = push
        .add_block(
            vec![exclusive(list_type), EntityType::Value(i32_type)],
            origin.clone(),
        )
        .unwrap();
    let formals = push.block(block).unwrap().parameters.clone();
    let [EntityId::Loan(xs), EntityId::Value(n)] = formals.as_slice() else {
        panic!("push parameters")
    };
    push.append_instruction(
        block,
        Operation::ContainerAppendInout {
            loan: *xs,
            element: *n,
        },
        vec![],
        origin.clone(),
    )
    .unwrap();
    push.set_terminator(
        block,
        TerminatorKind::Return { values: vec![] },
        origin.clone(),
    )
    .unwrap();
    let alternate_callee = module
        .add_function("push_other", vec![], origin.clone())
        .unwrap();
    let other = module.function_mut(alternate_callee).unwrap();
    let entry = other
        .add_block(
            vec![exclusive(list_type), EntityType::Value(i32_type)],
            origin.clone(),
        )
        .unwrap();
    other
        .set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            origin.clone(),
        )
        .unwrap();
    let caller_row = names
        .names()
        .index()
        .declarations()
        .get(declaration(&names, "p", "f").index())
        .unwrap();
    let caller_span = file.ast().items().get(caller_row.root()).unwrap().span();
    let function_id = module
        .add_function(
            "f",
            vec![],
            if local {
                Origin::Source(caller_span)
            } else {
                origin.clone()
            },
        )
        .unwrap();
    let function = module.function_mut(function_id).unwrap();
    let parameters = if local {
        vec![EntityType::Value(i32_type), EntityType::Value(i32_type)]
    } else if element {
        vec![
            exclusive(owner_list),
            EntityType::Value(i32_type),
            EntityType::Value(i32_type),
        ]
    } else {
        // Independent same-type formal is here only for the wrong-parent mutation.
        vec![
            exclusive(owner_type),
            exclusive(owner_type),
            EntityType::Value(i32_type),
        ]
    };
    let block = function.add_block(parameters, origin.clone()).unwrap();
    let parameters = function.block(block).unwrap().parameters.clone();
    let mut alternate_owner = None;
    let mut local_owner = None;
    let (parent, parent_origin, alternate) = if element {
        let (owner, index) = if local {
            use lang_frontend::ownership_checking::UnitLoweringFacts;
            let proof = _owned
                .ownership()
                .vpl01(typed.types(), source_call)
                .expect("actual ordinary local receipt");
            let (_, _, initializer_span) =
                proof.local_formation().expect("actual root construction");
            let alternate_span = typed
                .types()
                .container_constructions()
                .iter()
                .find_map(|row| {
                    let span = nodes.get(row.expression().expression()).ok()?.span();
                    (sources.slice(span).ok()? == "mutableListOf(V(mutableListOf(7), R(9)))")
                        .then_some(span)
                })
                .expect("actual other same-type construction");
            assert_ne!(initializer_span, alternate_span);
            let mut construct = |at| {
                let (_, values) = function
                    .append_instruction(
                        block,
                        Operation::ContainerConstruct {
                            container: owner_list,
                            elements: Vec::new(),
                        },
                        vec![EntityType::Value(owner_list)],
                        Origin::Source(at),
                    )
                    .unwrap();
                let [EntityId::Value(value)] = values.as_slice() else {
                    panic!("local owner")
                };
                *value
            };
            let first = construct(initializer_span);
            let second = construct(alternate_span);
            local_owner = Some(first);
            alternate_owner = Some(second);
            let [EntityId::Value(index), EntityId::Value(append)] = parameters.as_slice() else {
                panic!("scalar slots")
            };
            source_identity =
                crate::ssa::refine::inline_projection_authority::attach_test_issued_local(
                    source_identity,
                    proof,
                    function_id,
                    caller_span,
                    (owner_type, list_type, owner_list),
                    EntityId::Value(first),
                    *index,
                    *append,
                )
                .expect("frozen local source identity");
            (EntityId::Value(first), *index)
        } else {
            let [owner @ EntityId::Loan(_), EntityId::Value(index), _] = parameters.as_slice()
            else {
                panic!("element parameters")
            };
            (*owner, *index)
        };
        let (_, place) = function
            .append_instruction(
                block,
                Operation::ContainerElementPlace { owner, index },
                vec![EntityType::Place(owner_type)],
                origin.clone(),
            )
            .unwrap();
        let [EntityId::Place(place)] = place.as_slice() else {
            panic!("element place")
        };
        let (_, parent) = function
            .append_instruction(
                block,
                Operation::BorrowBegin {
                    place: *place,
                    kind: LoanKind::Exclusive,
                },
                vec![exclusive(owner_type)],
                origin.clone(),
            )
            .unwrap();
        let [EntityId::Loan(parent)] = parent.as_slice() else {
            panic!("element loan")
        };
        (
            *parent,
            PrivateInlineParent::Element {
                owner,
                place: *place,
                index,
            },
            None,
        )
    } else {
        let [EntityId::Loan(parent), EntityId::Loan(alternate), _] = parameters.as_slice() else {
            panic!("direct parents")
        };
        (
            *parent,
            PrivateInlineParent::Parameter { entry_index: 0 },
            Some(*alternate),
        )
    };
    let EntityId::Value(value) = parameters[if local { 1 } else { 2 }] else {
        panic!("scalar")
    };
    let (formation, child) = function
        .append_instruction(
            block,
            Operation::PrivateExclusiveInlineFieldLoan(PrivateInlineProjection {
                base: parent,
                field: 0,
            }),
            vec![exclusive(list_type)],
            Origin::Source(projection_span),
        )
        .unwrap();
    let [EntityId::Loan(child)] = child.as_slice() else {
        panic!("inline loan")
    };
    let child = *child;
    let (operation, use_) = if direct {
        (
            Operation::DirectCall {
                receiver: None,
                callee,
                arguments: vec![EntityId::Loan(child), EntityId::Value(value)],
            },
            PrivateInlineConsumer::Direct {
                callee,
                parameter: 0,
            },
        )
    } else {
        (
            Operation::ContainerAppendInout {
                loan: child,
                element: value,
            },
            PrivateInlineConsumer::Append { element: value },
        )
    };
    let (consumer, _) = function
        .append_instruction(block, operation, vec![], origin.clone())
        .unwrap();
    let (end, _) = function
        .append_instruction(
            block,
            Operation::BorrowEnd { loan: child },
            vec![],
            origin.clone(),
        )
        .unwrap();
    if element {
        function
            .append_instruction(
                block,
                Operation::BorrowEnd { loan: parent },
                vec![],
                origin.clone(),
            )
            .unwrap();
    }
    for owner in alternate_owner.into_iter().chain(local_owner) {
        function
            .append_instruction(block, Operation::Drop { owner }, Vec::new(), origin.clone())
            .unwrap();
    }
    function
        .set_terminator(block, TerminatorKind::Return { values: vec![] }, origin)
        .unwrap();
    let receipt = PrivateInlineReceipt {
        parent,
        parent_origin,
        owner_type,
        field_type: list_type,
        field_index: 0,
        declaration: decl,
        field_symbol: field.symbol(),
        nominal_span,
        field_span: field.span(),
        projection_span,
        source_call,
        call_span,
        formation,
        consumer,
        use_,
        end,
    };
    function.private_inline_receipts.insert(
        child,
        crate::ssa::model::definition::PrivateInlineAuthorization::new_synthetic(
            source_identity,
            receipt,
        ),
    );
    Fixture {
        program,
        module: module_id,
        function: function_id,
        child,
        alternate,
        alternate_callee,
        alternate_owner,
        receipt,
        wrong_declaration,
        wrong_field,
        wrong_call,
    }
}

// Each mutation receives the identities from its own freshly validated source
// view and the exact Program it produced, never another fixture's map or IDs.
fn mutated_program(
    element: bool,
    direct: bool,
    mutate: impl FnOnce(&Fixture, &mut Function),
) -> Program {
    let mut fixture = synthetic_fixture(element, direct);
    let mut program = std::mem::take(&mut fixture.program);
    mutate(
        &fixture,
        program
            .module_mut(fixture.module)
            .unwrap()
            .function_mut(fixture.function)
            .unwrap(),
    );
    program
}

fn reject(element: bool, direct: bool, mutate: impl FnOnce(&Fixture, &mut Function)) {
    let program = mutated_program(element, direct, mutate);
    assert!(verify_program(&program).is_err());
    assert!(crate::llvm::render_verified_program(&program).is_err());
}

fn reject_contract(element: bool, direct: bool, mutate: impl FnOnce(&Fixture, &mut Function)) {
    let program = mutated_program(element, direct, mutate);
    let errors = verify_program(&program).unwrap_err();
    assert!(
        errors.errors.iter().any(|error| matches!(
            error.kind,
            VerifyErrorKind::OperationContract { reason: CONTRACT }
        )),
        "{errors:?}"
    );
    assert!(crate::llvm::render_verified_program(&program).is_err());
}

#[test]
fn private_inline_projection_exact_loan_receipt_and_inline_gep() {
    for element in [false, true] {
        for direct in [false, true] {
            let fixture = synthetic_fixture(element, direct);
            verify_program(&fixture.program).expect("bounded private physical receipt");
            let ir = crate::llvm::render_verified_program(&fixture.program)
                .expect("verified inline GEP");
            let actor = format!("define internal void @f{}.f(", fixture.function.index());
            let body = ir
                .lines()
                .skip_while(|line| !line.starts_with(&actor))
                .skip(1)
                .take_while(|line| *line != "}")
                .map(str::trim)
                .collect::<Vec<_>>();
            let parent = match fixture.receipt.parent_origin {
                PrivateInlineParent::Parameter { .. } => {
                    format!("%l{}", fixture.receipt.parent.index())
                }
                PrivateInlineParent::Element { place, .. } => format!("%p{}.slot", place.index()),
            };
            let child = format!("%l{}", fixture.child.index());
            let gep_prefix = format!("{child} = getelementptr inbounds ");
            let gep_suffix = format!(", ptr {parent}, i32 0, i32 {}", fixture.receipt.field_index);
            assert_eq!(
                body.iter()
                    .filter(|line| line.starts_with(&gep_prefix) && line.ends_with(&gep_suffix))
                    .count(),
                1,
                "{ir}"
            );
            match fixture.receipt.use_ {
                PrivateInlineConsumer::Append { .. } => {
                    let name = format!(
                        "%append.i{}.header = load ",
                        fixture.receipt.consumer.index()
                    );
                    let child_ptr = format!(", ptr {child}, align ");
                    assert_eq!(
                        body.iter()
                            .filter(|line| line.starts_with(&name) && line.contains(&child_ptr))
                            .count(),
                        1,
                        "{ir}"
                    );
                    assert_eq!(
                        body.iter()
                            .filter(|line| line.starts_with("store ") && line.contains(&child_ptr))
                            .count(),
                        1,
                        "{ir}"
                    );
                }
                PrivateInlineConsumer::Direct { callee, .. } => {
                    let target = format!("call void @f{}.push(ptr {child}, i32 ", callee.index());
                    assert_eq!(
                        body.iter().filter(|line| line.starts_with(&target)).count(),
                        1,
                        "{ir}"
                    );
                }
            }
            for mutate in [0, 1, 2, 3] {
                reject_contract(element, direct, |fixture, function| {
                    let receipt = &mut function
                        .private_inline_receipts
                        .get_mut(&fixture.child)
                        .unwrap()
                        .receipt;
                    match mutate {
                        0 => receipt.declaration = fixture.wrong_declaration,
                        1 => receipt.field_symbol = fixture.wrong_field,
                        2 => receipt.source_call = fixture.wrong_call,
                        _ => receipt.field_span = receipt.nominal_span,
                    }
                });
            }
            reject_contract(element, direct, |_, function| {
                function.private_inline_receipts.clear();
            });
            reject(element, direct, |fixture, function| {
                let projection = &mut function.instructions[fixture.receipt.formation.index()];
                projection.operation =
                    Operation::PrivateExclusiveInlineFieldLoan(PrivateInlineProjection {
                        base: fixture.receipt.parent,
                        field: 1,
                    });
            });
            reject_contract(element, direct, |fixture, function| {
                let receipt = &mut function
                    .private_inline_receipts
                    .get_mut(&fixture.child)
                    .unwrap()
                    .receipt;
                receipt.call_span = receipt.field_span;
            });
            reject_contract(element, direct, |fixture, function| {
                let receipt = &mut function
                    .private_inline_receipts
                    .get_mut(&fixture.child)
                    .unwrap()
                    .receipt;
                receipt.consumer = receipt.end;
            });
            reject(element, direct, |fixture, function| {
                function.instructions[fixture.receipt.end.index()].operation =
                    Operation::BorrowEnd {
                        loan: fixture.receipt.parent,
                    };
            });
            reject(element, direct, |fixture, function| {
                let entry = function.blocks.first_mut().unwrap();
                let index = entry
                    .instructions
                    .iter()
                    .position(|&id| id == fixture.receipt.consumer)
                    .unwrap();
                entry.instructions.swap(index, index + 1);
            });
            if fixture.alternate.is_some() {
                reject_contract(element, direct, |fixture, function| {
                    let other = fixture.alternate.expect("fresh alternate parent");
                    function.instructions[fixture.receipt.formation.index()].operation =
                        Operation::PrivateExclusiveInlineFieldLoan(PrivateInlineProjection {
                            base: other,
                            field: 0,
                        });
                });
            }
            if matches!(
                fixture.receipt.parent_origin,
                PrivateInlineParent::Element { .. }
            ) {
                reject_contract(element, direct, |fixture, function| {
                    let PrivateInlineParent::Element { place, .. } = fixture.receipt.parent_origin
                    else {
                        panic!("fresh element parent")
                    };
                    let Definition::InstructionResult { instruction, .. } =
                        function.entity(EntityId::Place(place)).unwrap().definition
                    else {
                        panic!("element place")
                    };
                    let EntityId::Value(other_index) = function.blocks[0].parameters[2] else {
                        panic!("other Int")
                    };
                    let Operation::ContainerElementPlace { index, .. } =
                        &mut function.instructions[instruction.index()].operation
                    else {
                        panic!("element")
                    };
                    *index = other_index;
                });
            }
            if matches!(fixture.receipt.use_, PrivateInlineConsumer::Direct { .. }) {
                reject_contract(element, direct, |fixture, function| {
                    let Operation::DirectCall { callee, .. } =
                        &mut function.instructions[fixture.receipt.consumer.index()].operation
                    else {
                        panic!("direct")
                    };
                    *callee = fixture.alternate_callee;
                });
                reject(element, direct, |fixture, function| {
                    let Operation::DirectCall { arguments, .. } =
                        &mut function.instructions[fixture.receipt.consumer.index()].operation
                    else {
                        panic!("direct")
                    };
                    arguments[1] = EntityId::Loan(fixture.child);
                });
            }
        }
    }
}

/// Change the operation AND mutable receipt consistently. The independently
/// issued source IDs and original local initializer must still reject them.
#[test]
fn ordinary_vpl_issued_local_index_and_append_identity_reject_swaps() {
    let positive = synthetic_fixture_kind(true, false, true);
    verify_program(&positive.program).expect("private local identity method");
    crate::llvm::render_verified_program(&positive.program)
        .expect("verified private local inline GEP");
    for mutation in [0, 1, 2, 3] {
        let mut fixture = synthetic_fixture_kind(true, false, true);
        let function = fixture
            .program
            .module_mut(fixture.module)
            .unwrap()
            .function_mut(fixture.function)
            .unwrap();
        let PrivateInlineParent::Element {
            owner,
            place,
            index,
        } = fixture.receipt.parent_origin
        else {
            panic!("element root")
        };
        let PrivateInlineConsumer::Append { element } = fixture.receipt.use_ else {
            panic!("append")
        };
        let Definition::InstructionResult {
            instruction: project,
            ..
        } = function.entity(EntityId::Place(place)).unwrap().definition
        else {
            panic!("project")
        };
        let alternate = fixture.alternate_owner.expect("other same-type list");
        match mutation {
            0 => {
                let Operation::ContainerElementPlace { owner, .. } =
                    &mut function.instructions[project.index()].operation
                else {
                    panic!("project")
                };
                *owner = EntityId::Value(alternate);
                let receipt = &mut function
                    .private_inline_receipts
                    .get_mut(&fixture.child)
                    .unwrap()
                    .receipt;
                receipt.parent_origin = PrivateInlineParent::Element {
                    owner: EntityId::Value(alternate),
                    place,
                    index,
                };
            }
            1 => {
                let Operation::ContainerElementPlace { index, .. } =
                    &mut function.instructions[project.index()].operation
                else {
                    panic!("project")
                };
                *index = element;
                let receipt = &mut function
                    .private_inline_receipts
                    .get_mut(&fixture.child)
                    .unwrap()
                    .receipt;
                receipt.parent_origin = PrivateInlineParent::Element {
                    owner,
                    place,
                    index: element,
                };
            }
            2 => {
                let Operation::ContainerAppendInout { element, .. } =
                    &mut function.instructions[fixture.receipt.consumer.index()].operation
                else {
                    panic!("append")
                };
                *element = index;
                function
                    .private_inline_receipts
                    .get_mut(&fixture.child)
                    .unwrap()
                    .receipt
                    .use_ = PrivateInlineConsumer::Append { element: index };
            }
            _ => {
                let Definition::InstructionResult { instruction, .. } =
                    function.entity(owner).unwrap().definition
                else {
                    panic!("local source")
                };
                let Definition::InstructionResult {
                    instruction: other, ..
                } = function
                    .entity(EntityId::Value(alternate))
                    .unwrap()
                    .definition
                else {
                    panic!("other source")
                };
                function.instructions[instruction.index()].origin =
                    function.instructions[other.index()].origin.clone();
            }
        }
        let errors = verify_program(&fixture.program).unwrap_err();
        assert!(
            errors.errors.iter().any(|error| matches!(
                error.kind,
                VerifyErrorKind::OperationContract { reason: CONTRACT }
            )),
            "mutation={mutation} {errors:?}"
        );
        assert!(crate::llvm::render_verified_program(&fixture.program).is_err());
    }
}
