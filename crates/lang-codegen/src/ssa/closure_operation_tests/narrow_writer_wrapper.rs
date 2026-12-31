//! First, deliberately non-production, proof stage of the ADR-0036 nested writer contract.
//! The incoming identities must eventually be issued from the source plan, not inferred from
//! the capture operand. No existing ownership/closure verifier gate is relaxed here.
use super::*;
use crate::ssa::model::{
    CallableSignature, CaptureSlot, Definition, Instruction, InstructionId, LoanId, ScalarConstant,
};
use lang_frontend::source::Span;

#[derive(Clone)]
struct Planned {
    root: LoanId,
    initial: ValueId,
    writer_source: Span,
    ingress_source: Span,
    writer: ValueId,
    writer_thunk: FunctionId,
    wrapper: ValueId,
    wrapper_thunk: FunctionId,
    formation: InstructionId,
    ingress: InstructionId,
    source: Span,
    writer_calls: Vec<Span>,
}

fn definition(f: &Function, id: EntityId) -> Option<&Instruction> {
    let Definition::InstructionResult {
        instruction,
        index: 0,
    } = f.entity(id)?.definition
    else {
        return None;
    };
    let row = f.instruction(instruction)?;
    (row.results == [id]).then_some(row)
}

fn unit_thunk(module: &Module, id: FunctionId, environment: SsaTypeId) -> Option<&Function> {
    let f = module.function(id)?;
    let entry = f.blocks.first()?;
    let [parameter] = entry.parameters.as_slice() else {
        return None;
    };
    if !matches!(f.entity(*parameter)?.ty, EntityType::Loan {kind: LoanKind::Shared, target} if target == environment)
        || !f.return_types.is_empty()
        || f.never_returns
        || f.receiver.is_some()
        || f.borrow_return.is_some()
        || f.carrier_return.is_some()
    {
        return None;
    }
    Some(f)
}

fn unit_layout(
    module: &Module,
    ty: SsaTypeId,
    mode: ClosureCaptureMode,
) -> Option<(SsaTypeId, SsaTypeId)> {
    let SsaTypeKind::ConcreteClosure {
        signature,
        environment,
        captures,
        ..
    } = module.type_kind(ty)?
    else {
        return None;
    };
    let [capture] = captures.as_slice() else {
        return None;
    };
    if !signature.parameters.is_empty()
        || !signature.returns.is_empty()
        || signature.never_returns
        || capture.mode != mode
    {
        return None;
    }
    Some((*environment, capture.ty))
}

fn result_loan(row: &Instruction) -> Option<LoanId> {
    let [EntityId::Loan(loan)] = row.results.as_slice() else {
        return None;
    };
    Some(*loan)
}

fn all_uses(f: &Function, id: EntityId) -> Vec<&Instruction> {
    f.instructions
        .iter()
        .filter(|row| row.operation.entities().contains(&id))
        .collect()
}

// Freeze each thunk's sole ingress in one pass. A bare entry or second
// formation poisons the identity; no candidate-driven module traversal.
#[derive(Default)]
struct ThunkEntries(std::collections::BTreeMap<FunctionId, Option<InstructionId>>);

impl ThunkEntries {
    fn new(module: &Module) -> Self {
        let mut this = Self::default();
        for row in module.functions.iter().flat_map(|f| &f.instructions) {
            let (target, formation) = match row.operation {
                Operation::ClosureConstruct { thunk, .. } => (thunk, Some(row.id)),
                Operation::FunctionAddress { target }
                | Operation::DirectCall { callee: target, .. }
                | Operation::BorrowCall { callee: target, .. }
                | Operation::RangeCall { callee: target, .. }
                | Operation::ContainerGenerate {
                    initializer: target,
                    ..
                } => (target, None),
                _ => continue,
            };
            this.0
                .entry(target)
                .and_modify(|entry| *entry = None)
                .or_insert(formation);
        }
        this
    }
    fn only_formation(&self, thunk: FunctionId, formation: InstructionId) -> bool {
        self.0.get(&thunk) == Some(&Some(formation))
    }
}

// Test-stage only: the writer's direct operation graph excludes all callables and opaque calls.
fn writer_body(f: &Function) -> Option<()> {
    // This fixture-stage proof intentionally accepts only the straight-line
    // projection / literal mutation / release shape. Checked arithmetic with
    // a genuine Abort edge and print temporaries require their own exact tape.
    let [block] = f.blocks.as_slice() else {
        return None;
    };
    let [EntityId::Loan(environment)] = block.parameters.as_slice() else {
        return None;
    };
    let [project, constant, mutate, end] = block.instructions.as_slice() else {
        return None;
    };
    let project = f.instruction(*project)?;
    if !matches!(project.operation, Operation::CaptureSlot(CaptureSlot::Project { environment: source, field: 0 }) if source==*environment)
    {
        return None;
    }
    let loan = result_loan(project)?;
    let constant = f.instruction(*constant)?;
    let [EntityId::Value(value)] = constant.results.as_slice() else {
        return None;
    };
    if !matches!(
        constant.operation,
        Operation::Constant(ScalarConstant::Integer(_))
    ) || !matches!(f.instruction(*mutate)?.operation, Operation::LoanMutate { loan: target, value: rhs } if target==loan && rhs==*value)
        || !matches!(f.instruction(*end)?.operation, Operation::BorrowEnd { loan: held } if held==loan)
        || !matches!(block.terminator.as_ref()?.kind, TerminatorKind::Return{ref values} if values.is_empty())
    {
        return None;
    }
    Some(())
}

// Single straight-line wrapper thunk, following only its own field 0.
// Each invocation reads the view projected from that exact field, never another source.
fn wrapper_body(f: &Function, expected: &[Span]) -> Option<()> {
    let [block] = f.blocks.as_slice() else {
        return None;
    };
    let [EntityId::Loan(environment)] = block.parameters.as_slice() else {
        return None;
    };
    if !matches!(block.terminator.as_ref()?.kind, TerminatorKind::Return {ref values} if values.is_empty())
    {
        return None;
    }
    let mut field = None;
    let mut view = None;
    let mut call_view = None;
    let mut calls = Vec::new();
    let mut invoked = false;
    let mut formed_field = false;
    let mut formed_view = false;
    for id in &block.instructions {
        let row = f.instruction(*id)?;
        match row.operation {
            Operation::SharedFieldLoan { base, field: 0 }
                if base == *environment && !formed_field =>
            {
                formed_field = true;
                field = Some(result_loan(row)?)
            }
            Operation::SharedReferenceFollow { source }
                if Some(source) == field && !formed_view =>
            {
                formed_view = true;
                view = Some(result_loan(row)?)
            }
            Operation::SharedReborrow { source } | Operation::CallableViewOf { source }
                if Some(source) == view && call_view.is_none() && view.is_some() =>
            {
                call_view = Some(result_loan(row)?);
                invoked = false;
            }
            Operation::CallableInvokeView {
                view: source,
                ref arguments,
            } if arguments.is_empty()
                && (Some(source) == view && call_view.is_none()
                    || Some(source) == call_view && !invoked) =>
            {
                calls.push(row.origin.span());
                invoked = true;
            }
            Operation::BorrowEnd { loan } if Some(loan) == call_view && invoked => {
                call_view = None;
            }
            Operation::BorrowEnd { loan } if Some(loan) == view && call_view.is_none() => {
                view = None;
            }
            Operation::BorrowEnd { loan } if Some(loan) == field && view.is_none() => {
                field = None;
            }
            _ => return None,
        }
    }
    (formed_field
        && formed_view
        && field.is_none()
        && view.is_none()
        && call_view.is_none()
        && (1..=2).contains(&calls.len())
        && calls == expected)
        .then_some(())
}

// This proof is deliberately tested independently of the existing verifier. It is only a
// candidate admission witness: source plan and actual ordinary emitter receipt are not wired.
fn certify(module: &Module, p: &Planned) -> Option<()> {
    let host = module.function(p.writer.function())?;
    let [block] = host.blocks.as_slice() else {
        return None;
    };
    if host.receiver.is_some()
        || host.borrow_return.is_some()
        || host.carrier_return.is_some()
        || host.never_returns
        || !host.return_types.is_empty()
        || !block.parameters.is_empty()
        || !matches!(block.terminator.as_ref()?.kind, TerminatorKind::Return {ref values} if values.is_empty())
    {
        return None;
    }
    let writer = definition(host, EntityId::Value(p.writer))?;
    let wrapper = definition(host, EntityId::Value(p.wrapper))?;
    if p.writer_source.source_id() != p.source.source_id()
        || p.ingress_source.source_id() != p.source.source_id()
        || p.writer_calls
            .iter()
            .any(|call| call.source_id() != p.source.source_id())
        || wrapper.id != p.formation
        || writer.origin.span() != p.writer_source
        || wrapper.origin.span() != p.source
        || writer.id == wrapper.id
    {
        return None;
    }
    let Operation::ClosureConstruct {
        closure: writer_ty,
        thunk: writer_thunk,
        ref captures,
    } = writer.operation
    else {
        return None;
    };
    let [ClosureCaptureOperand::Exclusive(held)] = captures.as_slice() else {
        return None;
    };
    let (writer_env, root_ty) = unit_layout(module, writer_ty, ClosureCaptureMode::Exclusive)?;
    if writer_thunk != p.writer_thunk
        || module.type_kind(root_ty)
            != Some(&SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            })
        || !matches!(definition(host,EntityId::Loan(*held))?.operation,
            Operation::ExclusiveRootReborrow{source} if source==p.root)
        || !matches!(
            definition(host, EntityId::Loan(p.root))?.operation,
            Operation::CaptureSlot(CaptureSlot::Open { value }) if value==p.initial
        )
    {
        return None;
    }
    let Operation::ClosureConstruct {
        closure: wrapper_ty,
        thunk: wrapper_thunk,
        ref captures,
    } = wrapper.operation
    else {
        return None;
    };
    let [ClosureCaptureOperand::Shared(view)] = captures.as_slice() else {
        return None;
    };
    let (wrapper_env, view_ty) = unit_layout(module, wrapper_ty, ClosureCaptureMode::Shared)?;
    let view_sig = module.callable_view_signature(view_ty)?;
    if wrapper_thunk != p.wrapper_thunk
        || !view_sig.parameters.is_empty()
        || !view_sig.returns.is_empty()
        || view_sig.never_returns
    {
        return None;
    }
    let view_row = definition(host, EntityId::Loan(*view))?;
    let Operation::CallableViewOf { source: parent } = view_row.operation else {
        return None;
    };
    let parent_row = definition(host, EntityId::Loan(parent))?;
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = parent_row.operation
    else {
        return None;
    };
    let place_row = definition(host, EntityId::Place(place))?;
    if !matches!(place_row.operation, Operation::RootPlace{owner} if owner==p.writer) {
        return None;
    }
    unit_thunk(module, p.writer_thunk, writer_env).and_then(writer_body)?;
    unit_thunk(module, p.wrapper_thunk, wrapper_env)
        .and_then(|f| wrapper_body(f, &p.writer_calls))?;
    let entries = ThunkEntries::new(module);
    if !entries.only_formation(p.writer_thunk, writer.id)
        || !entries.only_formation(p.wrapper_thunk, wrapper.id)
    {
        return None;
    }

    // Validate the local linear tape, including all uses of the owner and borrowed descriptors.
    let writer_uses = all_uses(host, EntityId::Value(p.writer));
    let wrapper_uses = all_uses(host, EntityId::Value(p.wrapper));
    let root_uses = all_uses(host, EntityId::Loan(p.root));
    let parent_uses = all_uses(host, EntityId::Loan(parent));
    let view_uses = all_uses(host, EntityId::Loan(*view));
    let place_uses = all_uses(host, EntityId::Place(place));
    let [writer_place, writer_drop] = writer_uses.as_slice() else {
        return None;
    };
    let [invoke, wrapper_drop] = wrapper_uses.as_slice() else {
        return None;
    };
    let [root_reborrow, root_close] = root_uses.as_slice() else {
        return None;
    };
    let [parent_view, parent_end] = parent_uses.as_slice() else {
        return None;
    };
    if writer_place.id != place_row.id
        || !matches!(writer_drop.operation,Operation::Drop{owner} if owner==p.writer)
        || invoke.id != p.ingress
        || invoke.origin.span() != p.ingress_source
        || !matches!(invoke.operation,Operation::CallableInvoke{callable,ref arguments} if callable==p.wrapper && arguments.is_empty())
        || !matches!(wrapper_drop.operation,Operation::Drop{owner} if owner==p.wrapper)
        || root_reborrow.id != definition(host, EntityId::Loan(*held))?.id
        || !matches!(root_close.operation,Operation::CaptureSlot(CaptureSlot::Close{slot}) if slot==p.root)
        || parent_view.id != view_row.id
        || !matches!(parent_end.operation,Operation::BorrowEnd{loan} if loan==parent)
        || !matches!(view_uses.as_slice(),[only] if only.id==wrapper.id)
        || !matches!(place_uses.as_slice(),[only] if only.id==parent_row.id)
        || !matches!(all_uses(host,EntityId::Loan(*held)).as_slice(),[only] if only.id==writer.id)
    {
        return None;
    }
    // Instruction construction order is verified by the actual sole basic block tape.
    let ordered = [
        definition(host, EntityId::Value(p.initial))?.id,
        definition(host, EntityId::Loan(p.root))?.id,
        root_reborrow.id,
        writer.id,
        place_row.id,
        parent_row.id,
        view_row.id,
        wrapper.id,
        invoke.id,
        wrapper_drop.id,
        parent_end.id,
        writer_drop.id,
        root_close.id,
    ];
    if block.instructions.as_slice() != ordered
        || block
            .terminator
            .as_ref()?
            .kind
            .entities()
            .iter()
            .any(|entity| {
                [
                    EntityId::Value(p.wrapper),
                    EntityId::Value(p.writer),
                    EntityId::Loan(p.root),
                    EntityId::Loan(*held),
                    EntityId::Loan(parent),
                    EntityId::Loan(*view),
                    EntityId::Place(place),
                ]
                .contains(entity)
            })
    {
        return None;
    }
    Some(())
}

fn append_loan(
    f: &mut Function,
    b: BlockId,
    op: Operation,
    ty: SsaTypeId,
    kind: LoanKind,
    origin: &Origin,
) -> LoanId {
    let (_, entities) = f
        .append_instruction(
            b,
            op,
            vec![EntityType::Loan { kind, target: ty }],
            origin.clone(),
        )
        .unwrap();
    let [EntityId::Loan(loan)] = entities.as_slice() else {
        panic!("loan")
    };
    *loan
}

fn append(f: &mut Function, b: BlockId, op: Operation, o: &Origin) -> InstructionId {
    f.append_instruction(b, op, vec![], o.clone()).unwrap().0
}

fn sample(repetitions: usize) -> (Program, Planned) {
    let mut sources = SourceMap::default();
    let src = sources
        .add_source(
            "wrapper-fixture.ko",
            "root writer wrapper ingress call1 call2 call3",
        )
        .unwrap();
    let span = |start, end| Origin::Source(sources.span(src, start, end).unwrap());
    let o = span(0, 4);
    let writer_source = span(5, 11);
    let wrapper_source = span(12, 19);
    let ingress_source = span(20, 27);
    let callsites = [span(28, 33), span(34, 39), span(40, 45)];
    let mut program = Program::default();
    let id = program.add_module("nested-writer-physical-candidate");
    let m = program.module_mut(id).unwrap();
    let int = m.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let ex = m.add_exclusive_reference_type(int).unwrap();
    let writer_env = m.add_aggregate_type("WriterEnv", vec![ex]).unwrap();
    let signature = CallableSignature {
        parameters: vec![],
        returns: vec![],
        never_returns: false,
    };
    let writer_ty = m
        .add_concrete_closure_signature(
            "Writer",
            signature.clone(),
            writer_env,
            vec![ClosureCaptureType {
                mode: ClosureCaptureMode::Exclusive,
                ty: int,
            }],
        )
        .unwrap();
    let view_ty = m.add_callable_view_type(signature.clone()).unwrap();
    let shared = m.add_shared_reference_type(view_ty).unwrap();
    let wrapper_env = m.add_aggregate_type("WrapperEnv", vec![shared]).unwrap();
    let wrapper_ty = m
        .add_concrete_closure_signature(
            "Wrapper",
            signature,
            wrapper_env,
            vec![ClosureCaptureType {
                mode: ClosureCaptureMode::Shared,
                ty: view_ty,
            }],
        )
        .unwrap();
    let (writer_thunk, b, _) = add_thunk(m, "writer", writer_env, &[], vec![], &o);
    let f = m.function_mut(writer_thunk).unwrap();
    let EntityId::Loan(environment) = f.block(b).unwrap().parameters[0] else {
        panic!("env")
    };
    let projection = append_loan(
        f,
        b,
        Operation::CaptureSlot(CaptureSlot::Project {
            environment,
            field: 0,
        }),
        int,
        LoanKind::Exclusive,
        &o,
    );
    let one = append_values(
        f,
        b,
        Operation::Constant(ScalarConstant::Integer(1)),
        &[int],
        &o,
    )[0];
    append(
        f,
        b,
        Operation::LoanMutate {
            loan: projection,
            value: one,
        },
        &o,
    );
    append(f, b, Operation::BorrowEnd { loan: projection }, &o);
    f.set_terminator(b, TerminatorKind::Return { values: vec![] }, o.clone())
        .unwrap();

    let (wrapper_thunk, b, _) = add_thunk(m, "wrapper", wrapper_env, &[], vec![], &o);
    let f = m.function_mut(wrapper_thunk).unwrap();
    let EntityId::Loan(environment) = f.block(b).unwrap().parameters[0] else {
        panic!("env")
    };
    let field = append_loan(
        f,
        b,
        Operation::SharedFieldLoan {
            base: environment,
            field: 0,
        },
        shared,
        LoanKind::Shared,
        &o,
    );
    let view = append_loan(
        f,
        b,
        Operation::SharedReferenceFollow { source: field },
        view_ty,
        LoanKind::Shared,
        &o,
    );
    for callsite in &callsites[..repetitions] {
        append(
            f,
            b,
            Operation::CallableInvokeView {
                view,
                arguments: vec![],
            },
            callsite,
        );
    }
    append(f, b, Operation::BorrowEnd { loan: view }, &o);
    append(f, b, Operation::BorrowEnd { loan: field }, &o);
    f.set_terminator(b, TerminatorKind::Return { values: vec![] }, o.clone())
        .unwrap();

    let (host, b, _) = add_function(m, "host", &[], vec![], &o);
    let f = m.function_mut(host).unwrap();
    let initial = append_values(
        f,
        b,
        Operation::Constant(ScalarConstant::Integer(0)),
        &[int],
        &o,
    )[0];
    let root = append_loan(
        f,
        b,
        Operation::CaptureSlot(CaptureSlot::Open { value: initial }),
        int,
        LoanKind::Exclusive,
        &o,
    );
    let held = append_loan(
        f,
        b,
        Operation::ExclusiveRootReborrow { source: root },
        int,
        LoanKind::Exclusive,
        &o,
    );
    let writer = append_values(
        f,
        b,
        Operation::ClosureConstruct {
            closure: writer_ty,
            thunk: writer_thunk,
            captures: vec![ClosureCaptureOperand::Exclusive(held)],
        },
        &[writer_ty],
        &writer_source,
    )[0];
    let EntityId::Place(place) = f
        .append_instruction(
            b,
            Operation::RootPlace { owner: writer },
            vec![EntityType::Place(writer_ty)],
            o.clone(),
        )
        .unwrap()
        .1[0]
    else {
        panic!("place")
    };
    let parent = append_loan(
        f,
        b,
        Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        },
        writer_ty,
        LoanKind::Shared,
        &o,
    );
    let view = append_loan(
        f,
        b,
        Operation::CallableViewOf { source: parent },
        view_ty,
        LoanKind::Shared,
        &o,
    );
    let (formation, entities) = f
        .append_instruction(
            b,
            Operation::ClosureConstruct {
                closure: wrapper_ty,
                thunk: wrapper_thunk,
                captures: vec![ClosureCaptureOperand::Shared(view)],
            },
            vec![EntityType::Value(wrapper_ty)],
            wrapper_source.clone(),
        )
        .unwrap();
    let wrapper = value(entities[0]);
    let ingress = append(
        f,
        b,
        Operation::CallableInvoke {
            callable: wrapper,
            arguments: vec![],
        },
        &ingress_source,
    );
    append(f, b, Operation::Drop { owner: wrapper }, &o);
    append(f, b, Operation::BorrowEnd { loan: parent }, &o);
    append(f, b, Operation::Drop { owner: writer }, &o);
    append_values(
        f,
        b,
        Operation::CaptureSlot(CaptureSlot::Close { slot: root }),
        &[int],
        &o,
    );
    f.set_terminator(b, TerminatorKind::Return { values: vec![] }, o.clone())
        .unwrap();
    (
        program,
        Planned {
            root,
            initial,
            writer_source: writer_source.span(),
            ingress_source: ingress_source.span(),
            writer,
            writer_thunk,
            wrapper,
            wrapper_thunk,
            formation,
            ingress,
            source: wrapper_source.span(),
            writer_calls: callsites[..repetitions].iter().map(Origin::span).collect(),
        },
    )
}

#[test]
fn narrow_wrapper_physical_candidate_rejects_identity_and_overlap_mutations() {
    for repetitions in [1, 2] {
        let (program, plan) = sample(repetitions);
        let m = &program.modules[0];
        assert_eq!(certify(m, &plan), Some(()));
        // Production intentionally remains denied at this stage.
        assert!(
            has_error(&program, |kind| matches!(
                kind,
                VerifyErrorKind::OperationContract {
                    reason: "a closure with exclusive captures cannot be captured"
                }
            )),
            "exact old denial: {:?}",
            verify_program(&program)
        );
        let mut wrong = plan.clone();
        wrong.writer = plan.wrapper;
        assert_eq!(certify(m, &wrong), None);
        let mut wrong = plan.clone();
        wrong.writer_thunk = plan.wrapper_thunk;
        assert_eq!(certify(m, &wrong), None);
        let mut wrong = plan.clone();
        wrong.ingress = plan.formation;
        assert_eq!(certify(m, &wrong), None);
        let mut wrong = plan.clone();
        wrong.writer_calls.clear();
        assert_eq!(certify(m, &wrong), None);
        let mut wrong = plan.clone();
        wrong.wrapper_thunk = plan.writer_thunk;
        assert_eq!(certify(m, &wrong), None);
    }
    let (mut program, plan) = sample(2);
    let m = &mut program.modules[0];
    let host = m.function_mut(plan.writer.function()).unwrap();
    let drop = host
        .instructions
        .iter()
        .position(|row| matches!(row.operation,Operation::Drop{owner} if owner==plan.wrapper))
        .unwrap();
    let end = host
        .instructions
        .iter()
        .position(|row| matches!(row.operation, Operation::BorrowEnd { .. }))
        .unwrap();
    host.blocks[0].instructions.swap(drop, end);
    assert_eq!(certify(m, &plan), None);
    // Swap the physical wrapper capture's source, leaving the independent plan unchanged.
    let (mut program, plan) = sample(2);
    let m = &mut program.modules[0];
    let host = m.function_mut(plan.writer.function()).unwrap();
    let Operation::ClosureConstruct { captures, .. } =
        &mut host.instructions[plan.formation.index()].operation
    else {
        panic!("wrapper")
    };
    captures[0] = ClosureCaptureOperand::Shared(plan.root);
    assert_eq!(certify(m, &plan), None);

    // A same-signature thunk substitution cannot be authenticated by signature alone.
    let (mut program, plan) = sample(2);
    let m = &mut program.modules[0];
    let host = m.function_mut(plan.writer.function()).unwrap();
    let Operation::ClosureConstruct { thunk, .. } =
        &mut host.instructions[plan.formation.index()].operation
    else {
        panic!("wrapper")
    };
    *thunk = plan.writer_thunk;
    assert_eq!(certify(m, &plan), None);

    let (mut program, plan) = sample(2);
    let m = &mut program.modules[0];
    m.function_mut(plan.writer.function())
        .unwrap()
        .never_returns = true;
    assert_eq!(certify(m, &plan), None);
    let (mut program, plan) = sample(2);
    let m = &mut program.modules[0];
    m.function_mut(plan.wrapper_thunk).unwrap().never_returns = true;
    assert_eq!(certify(m, &plan), None);
    let (program, plan) = sample(3);
    assert_eq!(certify(&program.modules[0], &plan), None);
}
