//! Independent replay of real ordinary returned-owner identities.
use super::*;
use lang_frontend::source::Span;

#[derive(Clone, Copy)]
pub(in crate::ssa) struct OwnedReturnSource<'a> {
    pub capture: Span,
    pub holder: Span,
    pub formation: Span,
    pub result_formation: Span,
    pub capture_deinit: Span,
    pub result_deinit: Option<Span>,
    pub projections: &'a [Span],
    pub invocations: &'a [Span],
    pub tail: Span,
}

fn result(row: &crate::ssa::model::Instruction) -> Option<ValueId> {
    match row.results.as_slice() {
        [EntityId::Value(id)] => Some(*id),
        _ => None,
    }
}

fn deinit_identity(
    module: &crate::ssa::model::Module,
    ty: SsaTypeId,
    span: Span,
) -> Option<FunctionId> {
    let id = module.deinit(ty)?;
    let function = module.function(id)?;
    let receiver = EntityType::Loan {
        kind: LoanKind::Shared,
        target: ty,
    };
    (function.origin == Origin::Source(span)
        && function.receiver == Some(receiver)
        && function.return_types.is_empty()
        && module
            .functions
            .iter()
            .filter(|row| row.origin == Origin::Source(span))
            .count()
            == 1)
        .then_some(id)
}

fn owned_returns(
    program: &crate::ssa::model::Program,
    entry: FunctionId,
    source: OwnedReturnSource<'_>,
) -> Option<()> {
    let module = program.module(entry.module())?;
    let caller = module.function(entry)?;
    let [block] = caller.blocks.as_slice() else {
        return None;
    };
    let at = |row: &crate::ssa::model::Instruction| {
        block.instructions.iter().position(|id| *id == row.id)
    };
    let alloc = |span| {
        one(caller, |row| {
            row.origin == Origin::Source(span)
                && matches!(row.operation, Operation::HeapAllocate { .. })
        })
    };
    let capture = alloc(source.capture)?;
    let holder = alloc(source.holder)?;
    let captured = result(capture)?;
    let stored = result(holder)?;
    let capture_ty = caller.entity(EntityId::Value(captured))?.ty.semantic_type();
    let holder_ty = caller.entity(EntityId::Value(stored))?.ty.semantic_type();
    let capture_deinit = deinit_identity(module, capture_ty, source.capture_deinit)?;
    if module.deinit(holder_ty).is_some() || captured == stored {
        return None;
    }
    let formation = one(caller, |row| {
        row.origin == Origin::Source(source.formation)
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
    if captures.as_slice() != [ClosureCaptureOperand::Owned(captured)] {
        return None;
    }
    let Operation::HeapAllocate {
        payload: holder_payload,
        ..
    } = holder.operation
    else {
        return None;
    };
    let aggregate = one(caller, |row| {
        row.results.as_slice() == [EntityId::Value(holder_payload)]
    })?;
    if !matches!(&aggregate.operation, Operation::AggregateConstruct { fields, .. } if fields.as_slice() == [result(formation)?])
    {
        return None;
    }
    let SsaTypeKind::ConcreteClosure { signature, .. } = module.type_kind(closure)? else {
        return None;
    };
    let [return_ty] = signature.returns.as_slice() else {
        return None;
    };
    if !signature.parameters.is_empty() || signature.never_returns {
        return None;
    }
    let worker = module.function(thunk)?;
    let [worker_block] = worker.blocks.as_slice() else {
        return None;
    };
    let [EntityId::Loan(env)] = worker_block.parameters.as_slice() else {
        return None;
    };
    let capture_read = one(worker, |row| {
        row.operation
            == Operation::SharedFieldLoan {
                base: *env,
                field: 0,
            }
    })?;
    let [EntityId::Loan(capture_loan)] = capture_read.results.as_slice() else {
        return None;
    };
    let worker_end = one(worker, |row| {
        row.operation
            == Operation::BorrowEnd {
                loan: *capture_loan,
            }
    })?;
    let worker_result = one(worker, |row| {
        row.origin == Origin::Source(source.result_formation)
            && if source.result_deinit.is_some() {
                matches!(row.operation, Operation::HeapAllocate { .. })
            } else {
                matches!(row.operation, Operation::StringClone { .. })
            }
    })?;
    let fresh = result(worker_result)?;
    if worker.origin != Origin::Source(source.formation)
        || worker.return_types.as_slice() != [*return_ty]
        || worker.entity(EntityId::Value(fresh))?.ty != EntityType::Value(*return_ty)
        || !matches!(&worker_block.terminator.as_ref()?.kind, TerminatorKind::Return { values } if values.as_slice() == [fresh])
        || worker
            .instructions
            .iter()
            .any(|row| row.operation == Operation::Drop { owner: fresh })
    {
        return None;
    }
    let resource = if let Some(span) = source.result_deinit {
        let id = deinit_identity(module, *return_ty, span)?;
        if id == capture_deinit
            || *return_ty == capture_ty
            || !matches!(
                module.type_kind(*return_ty),
                Some(SsaTypeKind::HeapOwner { .. })
            )
        {
            return None;
        }
        let Operation::HeapAllocate { owner, payload } = worker_result.operation else {
            return None;
        };
        let aggregate = one(worker, |row| {
            row.results.as_slice() == [EntityId::Value(payload)]
        })?;
        let read = one(worker, |row| {
            row.operation
                == Operation::HeapFieldRead {
                    receiver: *capture_loan,
                    field: 0,
                }
        })?;
        if owner != *return_ty
            || !matches!(&aggregate.operation, Operation::AggregateConstruct { fields, .. } if fields.as_slice() == [result(read)?])
        {
            return None;
        }
        true
    } else {
        if !matches!(module.type_kind(*return_ty), Some(SsaTypeKind::StringOwner))
            || module.deinit(*return_ty).is_some()
        {
            return None;
        }
        let Operation::StringClone { source: loan } = worker_result.operation else {
            return None;
        };
        let field = one(worker, |row| {
            row.results.as_slice() == [EntityId::Loan(loan)]
        })?;
        if !matches!(field.operation, Operation::SharedHeapFieldLoan { base, field: 0 } if base == *capture_loan)
        {
            return None;
        }
        let end = one(worker, |row| row.operation == Operation::BorrowEnd { loan })?;
        if !(worker_result.id.index() < end.id.index() && end.id.index() < worker_end.id.index()) {
            return None;
        }
        false
    };
    let tail = one(caller, |row| {
        row.origin == Origin::Source(source.tail)
            && matches!(row.operation, Operation::PrintString { .. })
    })?;
    let holder_drop = one(caller, |row| {
        row.operation == Operation::Drop { owner: stored }
    })?;
    if caller
        .instructions
        .iter()
        .any(|row| row.operation == Operation::Drop { owner: captured })
        || at(tail)? >= at(holder_drop)?
    {
        return None;
    }
    if source.projections.len() != 2 || source.invocations.len() != 2 {
        return None;
    }
    let mut owners = Vec::new();
    let mut retirements = Vec::new();
    let mut ends = Vec::new();
    let mut loans = std::collections::BTreeSet::new();
    for (projection_span, call_span) in source.projections.iter().zip(source.invocations) {
        let field = one(caller, |row| {
            row.origin == Origin::Source(*projection_span)
                && matches!(row.operation, Operation::FieldPlace { field: 0, .. })
        })?;
        let Operation::FieldPlace { base, .. } = field.operation else {
            return None;
        };
        let [EntityId::Place(place)] = field.results.as_slice() else {
            return None;
        };
        one(caller, |row| {
            row.results.as_slice() == [EntityId::Place(base)]
                && row.operation == Operation::HeapPayloadPlace { owner: stored }
        })?;
        let borrow = one(caller, |row| {
            row.operation
                == Operation::BorrowBegin {
                    place: *place,
                    kind: LoanKind::Shared,
                }
        })?;
        let [EntityId::Loan(source_loan)] = borrow.results.as_slice() else {
            return None;
        };
        let view = one(caller, |row| {
            row.operation
                == Operation::CallableViewOf {
                    source: *source_loan,
                }
        })?;
        let [EntityId::Loan(lent)] = view.results.as_slice() else {
            return None;
        };
        if !loans.insert(*source_loan) || !loans.insert(*lent) {
            return None;
        }
        let call = one(caller, |row| {
            row.origin == Origin::Source(*call_span)
                && matches!(&row.operation, Operation::CallableInvokeView { view, arguments } if *view == *lent && arguments.is_empty())
        })?;
        let owner = result(call)?;
        if owner == captured
            || owner == stored
            || owners.contains(&owner)
            || caller.entity(EntityId::Value(owner))?.ty != EntityType::Value(*return_ty)
        {
            return None;
        }
        let end_view = one(caller, |row| {
            row.operation == Operation::BorrowEnd { loan: *lent }
        })?;
        let end_source = one(caller, |row| {
            row.operation == Operation::BorrowEnd { loan: *source_loan }
        })?;
        let drop = one(caller, |row| row.operation == Operation::Drop { owner })?;
        if !(at(borrow)? < at(view)?
            && at(view)? < at(call)?
            && at(call)? < at(end_view)?
            && at(end_view)? < at(end_source)?
            && at(end_source)? < at(drop)?
            && at(drop)? < at(holder_drop)?)
        {
            return None;
        }
        if resource {
            let root = one(caller, |row| {
                row.operation == Operation::RootPlace { owner }
            })?;
            let [EntityId::Place(place)] = root.results.as_slice() else {
                return None;
            };
            let begin = one(caller, |row| {
                row.operation
                    == Operation::BorrowBegin {
                        place: *place,
                        kind: LoanKind::Shared,
                    }
            })?;
            let [EntityId::Loan(loan)] = begin.results.as_slice() else {
                return None;
            };
            let read = one(caller, |row| {
                row.operation
                    == Operation::HeapFieldRead {
                        receiver: *loan,
                        field: 0,
                    }
            })?;
            let end = one(caller, |row| {
                row.operation == Operation::BorrowEnd { loan: *loan }
            })?;
            let read_value = result(read)?;
            let scalar = one(caller, |row| {
                row.operation == Operation::StringFromScalar { scalar: read_value }
            })?;
            if !(at(end_source)? < at(begin)?
                && at(begin)? < at(read)?
                && at(read)? < at(end)?
                && at(end)? < at(scalar)?
                && at(scalar)? < at(tail)?)
                || at(drop)? <= at(tail)?
            {
                return None;
            }
        } else {
            let root = one(caller, |row| {
                row.operation == Operation::RootPlace { owner }
            })?;
            let [EntityId::Place(place)] = root.results.as_slice() else {
                return None;
            };
            let begin = one(caller, |row| {
                row.operation
                    == Operation::BorrowBegin {
                        place: *place,
                        kind: LoanKind::Shared,
                    }
            })?;
            let [EntityId::Loan(loan)] = begin.results.as_slice() else {
                return None;
            };
            let print = one(caller, |row| {
                row.operation == Operation::PrintString { value: *loan }
            })?;
            let end = one(caller, |row| {
                row.operation == Operation::BorrowEnd { loan: *loan }
            })?;
            if !(at(end_source)? < at(begin)?
                && at(begin)? < at(print)?
                && at(print)? < at(end)?
                && at(end)? < at(drop)?
                && at(drop)? < at(tail)?)
            {
                return None;
            }
        }
        owners.push(owner);
        retirements.push(at(drop)?);
        ends.push(at(end_source)?);
    }
    if !matches!(retirements.as_slice(), [first, second] if if resource { first > second } else { first < second })
        || ends[0] >= ends[1]
    {
        return None;
    }
    Some(())
}

pub(in crate::ssa) fn verify_ordinary_owned_returns(
    program: &crate::ssa::model::Program,
    entry: FunctionId,
    source: OwnedReturnSource<'_>,
) {
    verify_program_for_lowering(program).expect("ordinary returned-owner SSA must verify");
    assert!(
        owned_returns(program, entry, source).is_some(),
        "ordinary returned-owner physical identity and cleanup mismatch"
    );
    crate::llvm::render_verified_program_with_entry(program, entry)
        .expect("ordinary returned-owner LLVM must render");
}
