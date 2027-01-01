//! Independent replay of the actual private direct-field lowering. The source
//! proof is separate from the emitted identities; never synthesize SSA or
//! accept a failed ordinary verification.
use super::*;
use crate::ssa::model::{
    ClosureCaptureOperand, Operation, ScalarConstant, TerminatorKind, ValueId,
};
use crate::ssa::verify::{VerifiedProgram, verify_program_for_lowering};
mod deinit;
mod ordinary_returns;
pub(in crate::ssa) use ordinary_returns::{OwnedReturnSource, verify_ordinary_owned_returns};

struct Evidence {
    literal: crate::ssa::model::InstructionId,
    deinit: FunctionId,
    prefix: crate::ssa::model::InstructionId,
    tail_literal: crate::ssa::model::InstructionId,
}

fn one(
    f: &crate::ssa::model::Function,
    pred: impl Fn(&crate::ssa::model::Instruction) -> bool,
) -> Option<&crate::ssa::model::Instruction> {
    let mut found = f.instructions.iter().filter(|row| pred(row));
    let row = found.next()?;
    found.next().is_none().then_some(row)
}

fn replay(
    verified: &VerifiedProgram<'_>,
    entry: FunctionId,
    view: &OwnedCompilationUnitView<'_, '_>,
    request: Request,
) -> Option<Evidence> {
    let program = verified.program();
    let module = program.module(entry.module())?;
    let caller = module.function(entry)?;
    let parsed = parsed_by_source_unit(view.inputs(), view.names()).ok()?;
    let span = |id: lang_frontend::type_checking::UnitExpressionId| {
        Some(
            parsed
                .get(id.source_unit().index())?
                .ast()
                .expressions()
                .get(id.expression())
                .ok()?
                .span(),
        )
    };
    let resource_span = span(request.resource_ctor)?;
    let formation_span = span(request.formation)?;
    let holder_span = span(request.constructor)?;
    let projection_span = span(request.projection)?;
    let invoke_span = span(request.invoke)?;
    let typed = view.types();
    let resource_descriptor = typed.construction(request.resource_ctor)?;
    let [argument] = resource_descriptor.arguments() else {
        return None;
    };
    let literal_span = span(argument.argument())?;
    let actual_literal = view
        .sources()
        .slice(literal_span)
        .ok()?
        .parse::<i128>()
        .ok()?;
    let [block] = caller.blocks.as_slice() else {
        return None;
    };
    if !matches!(block.terminator.as_ref()?.kind, TerminatorKind::Return {ref values} if values.is_empty())
    {
        return None;
    }
    let value = |row: &crate::ssa::model::Instruction| match row.results.as_slice() {
        [EntityId::Value(v)] => Some(*v),
        _ => None,
    };
    let producer = |v: ValueId| one(caller, |row| row.results.as_slice() == [EntityId::Value(v)]);
    let literal = one(caller, |row| {
        row.origin == Origin::Source(literal_span)
            && row.operation == Operation::Constant(ScalarConstant::Integer(actual_literal))
    })?;
    let resource = one(caller, |row| {
        row.origin == Origin::Source(resource_span)
            && matches!(row.operation, Operation::HeapAllocate { .. })
    })?;
    let Operation::HeapAllocate {
        owner: resource_type,
        payload: resource_payload,
    } = resource.operation
    else {
        return None;
    };
    let payload = producer(resource_payload)?;
    if !matches!(&payload.operation, Operation::AggregateConstruct{fields,..} if fields.as_slice()==[value(literal)?])
    {
        return None;
    }
    let formation = one(caller, |row| {
        row.origin == Origin::Source(formation_span)
            && matches!(row.operation, Operation::ClosureConstruct { .. })
    })?;
    let Operation::ClosureConstruct {
        closure,
        thunk,
        ref captures,
    } = formation.operation
    else {
        return None;
    };
    if captures.as_slice() != [ClosureCaptureOperand::Owned(value(resource)?)] {
        return None;
    }
    let holder = one(caller, |row| {
        row.origin == Origin::Source(holder_span)
            && matches!(row.operation, Operation::HeapAllocate { .. })
    })?;
    let Operation::HeapAllocate {
        owner: holder_type,
        payload: holder_payload,
    } = holder.operation
    else {
        return None;
    };
    let holder_aggregate = producer(holder_payload)?;
    if !matches!(&holder_aggregate.operation, Operation::AggregateConstruct{fields,..} if fields.as_slice()==[value(formation)?])
    {
        return None;
    }
    let Some(SsaTypeKind::HeapOwner {
        payload: Some(stored),
        ..
    }) = module.type_kind(holder_type)
    else {
        return None;
    };
    if !matches!(module.type_kind(*stored),Some(SsaTypeKind::Aggregate{fields,..}) if fields.as_slice()==[closure])
        || module.deinit(holder_type).is_some()
    {
        return None;
    }
    let (deinit, prefix) = deinit::replay_deinit(module, resource_type, view, request, &parsed)?;
    let holder_value = value(holder)?;
    let place = one(caller, |row| {
        row.operation
            == Operation::HeapPayloadPlace {
                owner: holder_value,
            }
    })?;
    let [EntityId::Place(base)] = place.results.as_slice() else {
        return None;
    };
    let field = one(caller, |row| {
        row.origin == Origin::Source(projection_span)
            && row.operation
                == Operation::FieldPlace {
                    base: *base,
                    field: 0,
                }
    })?;
    let [EntityId::Place(field_place)] = field.results.as_slice() else {
        return None;
    };
    let loan = one(caller, |row| {
        row.operation
            == Operation::BorrowBegin {
                place: *field_place,
                kind: LoanKind::Shared,
            }
    })?;
    let [EntityId::Loan(source)] = loan.results.as_slice() else {
        return None;
    };
    let view_row = one(caller, |row| {
        row.operation == Operation::CallableViewOf { source: *source }
    })?;
    let [EntityId::Loan(lent)] = view_row.results.as_slice() else {
        return None;
    };
    let invocation = one(caller, |row| {
        row.origin == Origin::Source(invoke_span)
            && matches!(&row.operation,Operation::CallableInvokeView{view,arguments} if *view==*lent && arguments.is_empty())
    })?;
    let end_view = one(caller, |row| {
        row.operation == Operation::BorrowEnd { loan: *lent }
    })?;
    let end_source = one(caller, |row| {
        row.operation == Operation::BorrowEnd { loan: *source }
    })?;
    let holder_drop = one(caller, |row| {
        row.operation
            == Operation::Drop {
                owner: holder_value,
            }
    })?;
    let invocation_value = value(invocation)?;
    let scalar = one(caller, |row| {
        row.operation
            == Operation::StringFromScalar {
                scalar: invocation_value,
            }
    })?;
    // The exact direct invocation result must reach the interpolated output.
    let scalar_value = value(scalar)?;
    let append = one(
        caller,
        |row| matches!(row.operation,Operation::StringAppend{fragment:EntityId::Value(v),..} if v==scalar_value),
    )?;
    let Operation::StringAppend { owner: seed, .. } = append.operation else {
        return None;
    };
    let seed_row = producer(seed)?;
    if !matches!(&seed_row.operation,Operation::StringLiteral{bytes,..} if bytes.is_empty()) {
        return None;
    }
    let append_value = value(append)?;
    let out_place = one(caller, |row| {
        row.operation
            == Operation::RootPlace {
                owner: append_value,
            }
    })?;
    let [EntityId::Place(out)] = out_place.results.as_slice() else {
        return None;
    };
    let out_loan = one(caller, |row| {
        row.operation
            == Operation::BorrowBegin {
                place: *out,
                kind: LoanKind::Shared,
            }
    })?;
    let [EntityId::Loan(out)] = out_loan.results.as_slice() else {
        return None;
    };
    let print = one(caller, |row| {
        row.operation == Operation::PrintString { value: *out }
    })?;
    let scalar_drop = one(caller, |row| {
        row.operation
            == Operation::Drop {
                owner: scalar_value,
            }
    })?;
    let output_end = one(caller, |row| {
        row.operation == Operation::BorrowEnd { loan: *out }
    })?;
    let output_drop = one(caller, |row| {
        row.operation
            == Operation::Drop {
                owner: append_value,
            }
    })?;
    let (tail_literal_span, tail_call_span) = deinit::tail_source(view, request, &parsed)?;
    let tail_literal = one(caller, |row| {
        row.origin == Origin::Source(tail_literal_span)
            && matches!(&row.operation,Operation::StringLiteral{bytes,..} if bytes.as_slice()==b"tail")
    })?;
    let tail_value = value(tail_literal)?;
    let tail_place = one(caller, |row| {
        row.origin == Origin::Source(tail_literal_span)
            && row.operation == Operation::RootPlace { owner: tail_value }
    })?;
    let [EntityId::Place(tail_root)] = tail_place.results.as_slice() else {
        return None;
    };
    let tail_begin = one(caller, |row| {
        row.origin == Origin::Source(tail_literal_span)
            && row.operation
                == Operation::BorrowBegin {
                    place: *tail_root,
                    kind: LoanKind::Shared,
                }
    })?;
    let [EntityId::Loan(tail_loan)] = tail_begin.results.as_slice() else {
        return None;
    };
    let tail_print = one(caller, |row| {
        row.origin == Origin::Source(tail_call_span)
            && row.operation == Operation::PrintString { value: *tail_loan }
    })?;
    let tail_end = one(caller, |row| {
        row.origin == Origin::Source(tail_call_span)
            && row.operation == Operation::BorrowEnd { loan: *tail_loan }
    })?;
    let tail_drop = one(caller, |row| {
        row.origin == Origin::Source(tail_literal_span)
            && row.operation == Operation::Drop { owner: tail_value }
    })?;
    use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};
    let mut drops = view
        .ownership()
        .drops()
        .iter()
        .filter(|row| row.target() == UnitDropTarget::Named(request.holder));
    let authored_drop = drops.next()?;
    if drops.next().is_some()
        || authored_drop.point() != UnitDropPoint::AfterStatement(request.lexical_exit)
        || authored_drop.is_conditional_temporary()
        || holder_drop.origin != Origin::Source(authored_drop.value_origin())
    {
        return None;
    }
    let expected = [
        literal.id,
        payload.id,
        resource.id,
        formation.id,
        holder_aggregate.id,
        holder.id,
        place.id,
        field.id,
        loan.id,
        view_row.id,
        invocation.id,
        end_view.id,
        end_source.id,
        scalar.id,
        seed_row.id,
        append.id,
        scalar_drop.id,
        out_place.id,
        out_loan.id,
        print.id,
        output_end.id,
        output_drop.id,
        tail_literal.id,
        tail_place.id,
        tail_begin.id,
        tail_print.id,
        tail_end.id,
        tail_drop.id,
        holder_drop.id,
    ];
    // Exact complete physical sequence, including the empty interpolation seed
    // after the scalar fragment and the separate six-op tail print. No extra,
    // duplicate or reordered instruction can enter this narrow replay.
    let exact = expected
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    if exact.len() != expected.len() || block.instructions.as_slice() != expected {
        return None;
    }
    let thunk = module.function(thunk)?;
    if thunk.origin != Origin::Source(formation_span) {
        return None;
    }
    let [b] = thunk.blocks.as_slice() else {
        return None;
    };
    let [EntityId::Loan(env)] = b.parameters.as_slice() else {
        return None;
    };
    let captured = one(thunk, |row| {
        row.operation
            == Operation::SharedFieldLoan {
                base: *env,
                field: 0,
            }
    })?;
    let [EntityId::Loan(c)] = captured.results.as_slice() else {
        return None;
    };
    let read = one(thunk, |row| {
        row.operation
            == Operation::HeapFieldRead {
                receiver: *c,
                field: 0,
            }
    })?;
    let end = one(thunk, |row| {
        row.operation == Operation::BorrowEnd { loan: *c }
    })?;
    if b.instructions.as_slice() != [captured.id, read.id, end.id]
        || !matches!(&b.terminator.as_ref()?.kind,TerminatorKind::Return{values} if values.as_slice()==[value(read)?])
    {
        return None;
    }
    Some(Evidence {
        literal: literal.id,
        deinit,
        prefix,
        tail_literal: tail_literal.id,
    })
}

/// Replay the real ordinary emitted object, not the private request route.
pub(in crate::ssa) fn verify_ordinary(
    program: &crate::ssa::model::Program,
    entry: FunctionId,
    view: &OwnedCompilationUnitView<'_, '_>,
    request: Request,
) {
    let verified = verify_program_for_lowering(program).expect("ordinary SSA must verify");
    assert!(
        replay(&verified, entry, view, request).is_some(),
        "ordinary source, owner, invocation, return and deinit identity must match"
    );
}

pub(in crate::ssa) fn exercise(
    view: &OwnedCompilationUnitView<'_, '_>,
    request: Request,
    native: bool,
) -> Result<(), LoweringError> {
    let (mut program, entry) = super::super::orchestrate::direct_field::lower(view, request)?;
    let missing = || LoweringError {
        kind: LoweringErrorKind::InvalidModel,
        span: None,
    };
    let verified = verify_program_for_lowering(&program).map_err(|_| missing())?;
    let evidence = replay(&verified, entry, view, request).ok_or_else(|| {
        if let Some(module) = program.module(entry.module()) {
            for actor in &module.functions {
                eprintln!(
                    "RCB08 actual actor {:?} {:?} {}",
                    actor.id, actor.origin, actor.name
                );
                for row in &actor.instructions {
                    eprintln!(
                        "  {:?} {:?} {:?} {:?}",
                        row.id, row.operation, row.results, row.origin
                    );
                }
                for block in &actor.blocks {
                    eprintln!("  {:?}", block.terminator);
                }
            }
        }
        missing()
    })?;
    crate::llvm::render_verified_program_with_entry(&program, entry).map_err(|_| missing())?;
    drop(verified);
    // Same-type constructor scalar mutation stays ordinary-valid but must
    // fail independent source replay. Restore whole exact function afterward.
    let original = program
        .module(entry.module())
        .and_then(|m| m.function(entry))
        .ok_or_else(missing)?
        .clone();
    let actor = program
        .module_mut(entry.module())
        .and_then(|m| m.function_mut(entry))
        .ok_or_else(missing)?;
    let row = actor
        .instructions
        .get_mut(evidence.literal.index())
        .ok_or_else(missing)?;
    let Operation::Constant(ScalarConstant::Integer(ref mut n)) = row.operation else {
        return Err(missing());
    };
    *n = n.checked_add(1).ok_or_else(missing)?;
    let wrong = verify_program_for_lowering(&program).map_err(|_| missing())?;
    if replay(&wrong, entry, view, request).is_some() {
        return Err(missing());
    }
    drop(wrong);
    *program
        .module_mut(entry.module())
        .and_then(|m| m.function_mut(entry))
        .ok_or_else(missing)? = original.clone();
    // A different tail literal stays valid under ordinary SSA verification,
    // but cannot satisfy the independent authored-output tape. Restore before
    // the existing extra-output mutation.
    let actor = program
        .module_mut(entry.module())
        .and_then(|m| m.function_mut(entry))
        .ok_or_else(missing)?;
    let tail = actor
        .instructions
        .get_mut(evidence.tail_literal.index())
        .ok_or_else(missing)?;
    let Operation::StringLiteral { bytes, .. } = &mut tail.operation else {
        return Err(missing());
    };
    *bytes = b"other".to_vec();
    let wrong_tail = verify_program_for_lowering(&program).map_err(|_| missing())?;
    if replay(&wrong_tail, entry, view, request).is_some() {
        return Err(missing());
    }
    drop(wrong_tail);
    *program
        .module_mut(entry.module())
        .and_then(|m| m.function_mut(entry))
        .ok_or_else(missing)? = original.clone();
    let actor = program
        .module_mut(entry.module())
        .and_then(|m| m.function_mut(entry))
        .ok_or_else(missing)?;
    let block = actor.blocks.first().ok_or_else(missing)?.id;
    let term = actor.blocks[block.index()]
        .terminator
        .take()
        .ok_or_else(missing)?;
    actor
        .append_instruction(
            block,
            Operation::PrintLiteral {
                bytes: b"unexpected\n".to_vec(),
            },
            Vec::new(),
            term.origin.clone(),
        )
        .map_err(|_| missing())?;
    actor.blocks[block.index()].terminator = Some(term);
    let extra = verify_program_for_lowering(&program).map_err(|_| missing())?;
    if replay(&extra, entry, view, request).is_some() {
        return Err(missing());
    }
    drop(extra);
    *program
        .module_mut(entry.module())
        .and_then(|m| m.function_mut(entry))
        .ok_or_else(missing)? = original;
    deinit::mutate_deinit(&mut program, &evidence, entry, view, request)?;
    let restored = verify_program_for_lowering(&program).map_err(|_| missing())?;
    if replay(&restored, entry, view, request).is_none() {
        return Err(missing());
    }
    if native {
        run_native(&program, view, entry);
    }
    Ok(())
}

// Only the already restored, source-authenticated private body is emitted.
fn run_native(program: &Program, view: &OwnedCompilationUnitView<'_, '_>, entry: FunctionId) {
    let directory = crate::native_tests::TestDirectory::create();
    let object = directory.join("program.o");
    let executable = directory.join("program");
    crate::llvm::emit_verified_object(program, view.sources(), entry, &object)
        .expect("verified private body emits an actual native object");
    crate::test_support::assert_native_object(&std::fs::read(&object).expect("read native object"));
    let mut link = std::process::Command::new(crate::test_support::clang());
    link.arg(&object).arg("-o").arg(&executable);
    if cfg!(target_os = "linux") {
        link.arg("-lm");
    }
    let linked = link.output().expect("system clang launches");
    assert!(linked.status.success(), "{linked:?}");
    let output = std::process::Command::new(&executable)
        .output()
        .expect("native private body runs");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"7\ntail\ndrop 7\n", "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}
