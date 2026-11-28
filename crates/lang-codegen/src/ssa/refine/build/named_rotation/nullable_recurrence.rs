use super::*;
use crate::ssa::{
    model::{EntityId, Function, FunctionId, LoanKind, ScalarConstant, SsaTypeId},
    refine::body::RAbort,
};
use lang_frontend::{
    ownership_checking::UnitIterationOwnershipPlan, type_checking::UnitSequentialIterationBinding,
};

pub(in crate::ssa) struct Recurrence {
    pub provider: UnitStatementId,
    pub flags: UnitSymbolId,
    pub element: UnitSymbolId,
    pub flag_ty: SsaTypeId,
    pub flags_ty: SsaTypeId,
    pub constructor_element: SsaTypeId,
    pub backing_list: SsaTypeId,
    pub concrete: SsaTypeId,
    pub thunk: FunctionId,
    pub aggregate: SsaTypeId,
    pub nullable: SsaTypeId,
    pub null: Span,
    pub read_flag: Span,
    pub constructor: Span,
    pub literal: (i128, Span),
    pub formation: Span,
    pub overwrite: Span,
    pub take: Span,
    pub invoke: Span,
    pub body_end: Span,
}

pub(in crate::ssa) fn emit(
    inputs: &NamedInputs<'_>,
    types: &RefineTypes<'_>,
    template: &UnitIterationOwnershipPlan,
    rec: Recurrence,
    function: &mut Function,
) -> Result<(), LoweringError> {
    use crate::ssa::refine::{body::ROp, emit};
    let missing = || error(LoweringErrorKind::MissingFact, inputs.span);
    let entry = function.entry_block().ok_or_else(missing)?;
    let arguments = function
        .block(entry)
        .ok_or_else(missing)?
        .parameters
        .clone();
    let [arg @ EntityId::Loan(_)] = arguments.as_slice() else {
        return Err(missing());
    };
    let borrow = EntityType::Loan {
        kind: LoanKind::Shared,
        target: rec.flags_ty,
    };
    if inputs.parameters != [rec.flags]
        || function.entity(*arg).is_none_or(|arg| arg.ty != borrow)
        || template.descriptor().statement() != rec.provider
    {
        return Err(missing());
    }
    let mut b = NamedBuilder::new(inputs, types);
    let flags = b.body.slot(borrow);
    b.body.parameters.push(flags);
    b.borrowed.insert(rec.flags, flags);
    let saved = b.value(
        ROp::NullableNull {
            nullable: rec.nullable,
        },
        EntityType::Value(rec.nullable),
        rec.null,
    )?;
    let phase = b.named_guarded_first(
        template,
        rec.provider.statement(),
        &UnitSequentialIterationBinding::Name(rec.element),
    )?;
    b.body.blocks[phase.header.0]
        .pinned
        .extend([saved, phase.protecting, phase.cursor]);
    b.body.blocks[phase.header.0].preserve_header = true;
    b.body.blocks[phase.zero.0]
        .pinned
        .extend([saved, phase.protecting]);

    // The new formation precedes any retirement of the incoming owner.
    let count = b.value(
        ROp::Constant(ScalarConstant::Integer(rec.literal.0)),
        EntityType::Value(rec.constructor_element),
        rec.literal.1,
    )?;
    let list = b.value(
        ROp::ContainerConstruct {
            container: rec.backing_list,
            elements: vec![count],
        },
        EntityType::Value(rec.backing_list),
        rec.constructor,
    )?;
    let fresh = b.value(
        ROp::ClosureConstruct {
            closure: rec.concrete,
            thunk: rec.thunk,
            captures: vec![list],
        },
        EntityType::Value(rec.concrete),
        rec.formation,
    )?;
    let packet = b.value(
        ROp::AggregateConstruct {
            aggregate: rec.aggregate,
            fields: vec![fresh],
        },
        EntityType::Value(rec.aggregate),
        rec.formation,
    )?;
    let fresh = b.value(
        ROp::NullableWrap {
            nullable: rec.nullable,
            owner: packet,
        },
        EntityType::Value(rec.nullable),
        rec.formation,
    )?;
    let flag = b.value(
        ROp::ReadLoan {
            loan: phase.element,
        },
        EntityType::Value(rec.flag_ty),
        rec.read_flag,
    )?;
    let [publish, take, abort, present, join] = core::array::from_fn(|_| b.body.block());
    b.terminate(
        RTerm::Branch {
            condition: flag,
            when_true: publish,
            when_false: take,
        },
        rec.read_flag,
    )?;

    b.enter(publish);
    b.push(ROp::Drop { owner: saved }, vec![], rec.overwrite)?;
    b.goto(join, rec.overwrite)?;
    b.enter(take);
    let proof = b.body.slot(EntityType::Loan {
        kind: LoanKind::Shared,
        target: rec.aggregate,
    });
    b.body.blocks[present.0].view = Some(proof);
    b.terminate(
        RTerm::NullBranch {
            owner: saved,
            when_null: abort,
            when_non_null: present,
        },
        rec.take,
    )?;
    b.enter(abort);
    b.terminate(RTerm::Abort(RAbort::NullAssertion), rec.take)?;
    b.enter(present);
    let taken = b.value(
        ROp::NullableTake {
            owner: saved,
            proof,
        },
        EntityType::Value(rec.aggregate),
        rec.take,
    )?;
    let old = b.value(
        ROp::AggregateExplode { aggregate: taken },
        EntityType::Value(rec.concrete),
        rec.take,
    )?;
    b.push(
        ROp::CallableInvoke {
            callable: old,
            arguments: vec![],
        },
        vec![],
        rec.invoke,
    )?;
    b.push(ROp::Drop { owner: old }, vec![], rec.invoke)?;
    b.goto(join, rec.invoke)?;

    b.enter(join);
    b.push(
        ROp::BorrowEnd {
            loan: phase.element,
        },
        vec![],
        rec.body_end,
    )?;
    b.push(ROp::Alias { source: fresh }, vec![saved], rec.body_end)?;
    b.rotation_close_independent(phase)?;
    // Empty seed has no payload; a carried value recursively owns C and its
    // list. The independent carried-exhaustion authority is checked at intake.
    b.push(ROp::Drop { owner: saved }, vec![], inputs.span)?;
    b.terminate(RTerm::Return(None), inputs.span)?;
    emit::emit(&b.body, function, entry, &arguments, inputs.span)
}
