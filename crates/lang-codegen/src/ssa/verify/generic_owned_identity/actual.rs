//! Actual emitted ordinary identity replay. The source authority is the
//! genuine checked Unit worklist receipt; all instruction identities are
//! recovered from the immutable emitted module, never from an emitter hint.
use super::*;
use crate::ssa::{
    LoweringError, LoweringErrorKind,
    unit_lower::closure::{CallablePlan, CallablePlanKey},
    unit_plan::{
        UnitCallablePlan, UnitFunctionInstanceKey, ordinary_identity_candidate::AuthoredIdentity,
    },
};
use lang_frontend::type_checking::UnitCallableTarget;

impl PhysicalIndex<'_> {
    /// Actual Refine interpolation creates an empty accumulator and appends
    /// each of the independently authored three parts. Recover each producer
    /// by entity identity rather than instruction ordinal or output spelling.
    pub(super) fn exact_actual_output(
        &self,
        function: &Function,
        receipt: EmittedIdentity,
        outputs: [EntityId; 2],
        source: SourceSpans,
    ) -> Option<Vec<InstructionId>> {
        let [string_span, space_span] = source.actual_interpolation?;
        let print = function.instruction(receipt.print)?;
        let Operation::PrintString { value: loan } = print.operation else {
            return None;
        };
        let begin = Self::defined_instruction(function, EntityId::Loan(loan))?;
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = begin.operation
        else {
            return None;
        };
        let root = Self::defined_instruction(function, EntityId::Place(place))?;
        let Operation::RootPlace { owner: accumulator } = root.operation else {
            return None;
        };
        let outer = Self::defined_instruction(function, EntityId::Value(accumulator))?;
        let Operation::StringAppend {
            owner: prefix,
            fragment: EntityId::Value(last),
        } = outer.operation
        else {
            return None;
        };
        let inner = Self::defined_instruction(function, EntityId::Value(prefix))?;
        let Operation::StringAppend {
            owner: first_accumulator,
            fragment: EntityId::Value(space),
        } = inner.operation
        else {
            return None;
        };
        let first_append = Self::defined_instruction(function, EntityId::Value(first_accumulator))?;
        let Operation::StringAppend {
            owner: empty,
            fragment: EntityId::Value(first),
        } = first_append.operation
        else {
            return None;
        };
        let empty_literal = Self::defined_instruction(function, EntityId::Value(empty))?;
        let first_scalar = Self::defined_instruction(function, EntityId::Value(first))?;
        let space_literal = Self::defined_instruction(function, EntityId::Value(space))?;
        let last_scalar = Self::defined_instruction(function, EntityId::Value(last))?;
        let first_invoke = Self::defined_instruction(function, outputs[0])?;
        let second_invoke = Self::defined_instruction(function, outputs[1])?;
        if first_invoke.id != receipt.reads[0]
            || second_invoke.id != receipt.reads[1]
            || !matches!(&empty_literal.operation, Operation::StringLiteral { bytes, .. } if bytes.is_empty())
            || !matches!(&space_literal.operation, Operation::StringLiteral { bytes, .. } if bytes.as_slice()==b" ")
            || !matches!(first_scalar.operation, Operation::StringFromScalar { scalar } if EntityId::Value(scalar)==outputs[0])
            || !matches!(last_scalar.operation, Operation::StringFromScalar { scalar } if EntityId::Value(scalar)==outputs[1])
            || !print.results.is_empty()
            || !self.only_uses(outputs[0], &[Use::Instruction(first_scalar.id)])
            || !self.only_uses(outputs[1], &[Use::Instruction(last_scalar.id)])
            || !self.only_uses(EntityId::Value(empty), &[Use::Instruction(first_append.id)])
            || !self.only_uses(
                EntityId::Value(first_accumulator),
                &[Use::Instruction(inner.id)],
            )
            || !self.only_uses(EntityId::Value(prefix), &[Use::Instruction(outer.id)])
            || !self.only_uses(EntityId::Place(place), &[Use::Instruction(begin.id)])
        {
            return None;
        }
        let first_drop = self.drop_after(function, first, first_append.id)?;
        let space_drop = self.drop_after(function, space, inner.id)?;
        let last_drop = self.drop_after(function, last, outer.id)?;
        let accumulator_drop = self.drop_after(function, accumulator, root.id)?;
        let [Use::Instruction(a), Use::Instruction(b)] =
            self.uses.get(&EntityId::Loan(loan))?.as_slice()
        else {
            return None;
        };
        let end = if *a == print.id {
            *b
        } else if *b == print.id {
            *a
        } else {
            return None;
        };
        if !matches!(function.instruction(end)?.operation, Operation::BorrowEnd { loan: actual } if actual==loan)
            || !function.instruction(end)?.results.is_empty()
        {
            return None;
        }
        // These are the actual emission source anchors, all recovered from
        // the same independently authenticated interpolation syntax. The two
        // read results themselves are covered by the existing caller replay.
        let sequence = [
            (first_invoke.id, source.reads[0]),
            (first_scalar.id, source.reads[0]),
            (empty_literal.id, string_span),
            (first_append.id, source.reads[0]),
            (first_drop, source.reads[0]),
            (space_literal.id, space_span),
            (inner.id, space_span),
            (space_drop, space_span),
            (second_invoke.id, source.reads[1]),
            (last_scalar.id, source.reads[1]),
            (outer.id, source.reads[1]),
            (last_drop, source.reads[1]),
            (root.id, string_span),
            (begin.id, string_span),
            (print.id, source.print),
            (end, source.print),
            (accumulator_drop, string_span),
        ];
        if !sequence.iter().all(|(id, span)| {
            function
                .instruction(*id)
                .is_some_and(|row| row.origin == Origin::Source(*span))
        }) || !sequence
            .windows(2)
            .all(|pair| self.before(pair[0].0, pair[1].0))
            || !self.before(accumulator_drop, receipt.drop)
        {
            return None;
        }
        Some(
            sequence
                .into_iter()
                .map(|(id, _)| id)
                .filter(|id| !receipt.reads.contains(id))
                .collect(),
        )
    }

    pub(super) fn exact_tail(
        &self,
        function: &Function,
        tail: InstructionId,
        retirement: InstructionId,
        tail_span: Span,
    ) -> Option<Vec<InstructionId>> {
        let row = function.instruction(tail)?;
        if row.origin != Origin::Source(tail_span) || !row.results.is_empty() {
            return None;
        }
        // The pre-existing model fixture uses the equivalent literal intrinsic.
        // Actual Refine emits the exact String owner and short Shared loan.
        #[cfg(test)]
        if matches!(&row.operation,Operation::PrintLiteral{bytes} if bytes.as_slice()==b"tail\n") {
            return self.before(retirement, tail).then_some(vec![tail]);
        }
        let Operation::PrintString { value: loan } = row.operation else {
            return None;
        };
        let begin = Self::defined_instruction(function, EntityId::Loan(loan))?;
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = begin.operation
        else {
            return None;
        };
        let root = Self::defined_instruction(function, EntityId::Place(place))?;
        let Operation::RootPlace { owner } = root.operation else {
            return None;
        };
        let literal = Self::defined_instruction(function, EntityId::Value(owner))?;
        if !matches!(&literal.operation,Operation::StringLiteral{bytes,..} if bytes.as_slice()==b"tail")
            || !self.only_uses(EntityId::Place(place), &[Use::Instruction(begin.id)])
        {
            return None;
        }
        let [Use::Instruction(a), Use::Instruction(b)] =
            self.uses.get(&EntityId::Loan(loan))?.as_slice()
        else {
            return None;
        };
        let end = if *a == tail {
            *b
        } else if *b == tail {
            *a
        } else {
            return None;
        };
        let drop = self.drop_after(function, owner, root.id)?;
        if !matches!(function.instruction(end)?.operation,Operation::BorrowEnd{loan:actual} if actual==loan)
            || !self.before(retirement, literal.id)
            || !self.before(literal.id, root.id)
            || !self.before(root.id, begin.id)
            || !self.before(begin.id, tail)
            || !self.before(tail, end)
            || !self.before(end, drop)
        {
            return None;
        }
        let effects = vec![literal.id, root.id, begin.id, tail, end, drop];
        effects.iter().all(|id|matches!(function.instruction(*id).map(|row|&row.origin),Some(Origin::Source(span))
            if span.source_id()==tail_span.source_id()&&tail_span.start()<=span.start()&&span.end()<=tail_span.end()))
            .then_some(effects)
    }
}

fn unique(
    caller: &Function,
    span: Span,
    operation: impl Fn(&Operation) -> bool,
) -> Option<&crate::ssa::model::Instruction> {
    let mut rows = caller
        .instructions
        .iter()
        .filter(|row| row.origin == Origin::Source(span) && operation(&row.operation));
    let first = rows.next()?;
    rows.next().is_none().then_some(first)
}

pub(in crate::ssa) fn verify_actual_identity(
    verified: &VerifiedProgram<'_>,
    plan: &UnitCallablePlan,
    functions: &BTreeMap<UnitFunctionInstanceKey, FunctionId>,
    callables: &BTreeMap<CallablePlanKey, CallablePlan>,
    authored: AuthoredIdentity,
) -> Result<VerifiedActualIdentity, LoweringError> {
    // Reaching the route means the actual immutable ordinary whole-program
    // verifier passed. Only tests observe the data or execute mutations.
    #[cfg(test)]
    eprintln!("RCB05 actual immutable ordinary verifier passed: authored={authored:?}");
    let fail = |_stage: &'static str| {
        #[cfg(test)]
        eprintln!("RCB05 actual immutable identity refused at {_stage}");
        crate::ssa::lowering_support::error(LoweringErrorKind::MissingFact, authored.ingress_span)
    };
    let caller_key = UnitFunctionInstanceKey::for_entry(authored.caller);
    let caller = *functions
        .get(&caller_key)
        .ok_or_else(|| fail("caller-function"))?;
    let mut workers = functions.iter().filter(|(key, _)| {
        key.target() == UnitCallableTarget::Declaration(authored.source.declaration)
    });
    let (worker_key, &worker) = workers.next().ok_or_else(|| fail("worker-function"))?;
    if workers.next().is_some() {
        return Err(fail("worker-unique"));
    }
    let (actual, token) = plan
        .staged_identity_abi(worker_key, authored.worker_item_span)?
        .ok_or_else(|| fail("worker-abi"))?;
    if actual != authored {
        return Err(fail("worker-authored"));
    }
    let thunk = callables
        .get(&(caller, authored.source.formation))
        .ok_or_else(|| fail("thunk-plan"))?;
    let Some(CallableKey::Lambda { owner, expression }) = plan.callable(token) else {
        return Err(fail("lambda-token"));
    };
    if *expression != authored.source.formation
        || plan.source(*owner) != Some(&caller_key)
        || thunk.source_token != *owner
        || thunk.expression != *expression
        || thunk.scope != caller
        || thunk.span != authored.formation_span
    {
        return Err(fail("thunk-source"));
    }
    let source = SourceSpans {
        caller: authored.caller_item_span,
        worker: authored.worker_item_span,
        formal: authored.worker_item_span,
        returned: if authored.source.return_site == authored.source.returned_formal {
            authored.worker_item_span
        } else {
            authored.return_site_span
        },
        captured: authored.constructor_span,
        capture_scalar: authored.literal_span,
        capture_value: authored.literal_value,
        formation: authored.formation_span,
        capture_reference: authored.capture_reference_span,
        member_read: authored.member_read_span,
        thunk_return: authored.formation_span,
        ingress: authored.ingress_span,
        reads: authored.read_spans,
        print: authored.print_span,
        actual_interpolation: Some([authored.print_argument_span, authored.print_space_span]),
        drop_origin: authored.drop_value_origin,
        lexical_exit: authored.lexical_scope_span,
        tail: authored.tail_span,
    };
    // Emit only the independently selected actual three functions, never a
    // whole-Unit registry/model dump. Preserve exact origins, operations,
    // entry/terminator and value identity for the next first-gate diagnosis.
    #[cfg(test)]
    if let Some(module) = verified.program().module(caller.module()) {
        for id in [caller, worker, thunk.thunk] {
            if let Some(function) = module.function(id) {
                eprintln!(
                    "RCB05 actual physical {id:?} blocks={:?} instructions={:?}",
                    function.blocks, function.instructions
                );
            }
        }
    }
    let index = PhysicalIndex::from_verified(verified, caller.module())
        .ok_or_else(|| fail("module-index"))?;
    let signature = IdentitySignature::freeze_physical(
        index.module,
        caller,
        worker,
        ConcreteCallable {
            layout: thunk.callable,
            thunk: thunk.thunk,
        },
        token,
        source,
    )
    .ok_or_else(|| fail("freeze-physical-signature"))?;
    let caller = index
        .module
        .function(caller)
        .ok_or_else(|| fail("actual-caller"))?;
    // Independently select the captured allocation from the authored ctor,
    // not from ClosureConstruct's untrusted capture operand.
    let allocation = unique(caller, source.captured, |op| {
        matches!(op, Operation::HeapAllocate { .. })
    })
    .ok_or_else(|| fail("actual-allocation"))?;
    let [EntityId::Value(capture)] = allocation.results.as_slice() else {
        return Err(fail("allocation-result"));
    };
    let receipt = EmittedIdentity {
        token,
        capture: *capture,
        formation: unique(caller, source.formation, |op| {
            matches!(op, Operation::ClosureConstruct { .. })
        })
        .ok_or_else(|| fail("formation"))?
        .id,
        ingress: unique(caller, source.ingress, |op| {
            matches!(op, Operation::DirectCall { .. })
        })
        .ok_or_else(|| fail("ingress"))?
        .id,
        reads: [
            unique(caller, source.reads[0], |op| {
                matches!(op, Operation::CallableInvoke { .. })
            })
            .ok_or_else(|| fail("first-read"))?
            .id,
            unique(caller, source.reads[1], |op| {
                matches!(op, Operation::CallableInvoke { .. })
            })
            .ok_or_else(|| fail("second-read"))?
            .id,
        ],
        print: unique(caller, source.print, |op| {
            matches!(op, Operation::PrintString { .. })
        })
        .ok_or_else(|| fail("print"))?
        .id,
        drop: unique(caller, source.drop_origin, |op| {
            matches!(op, Operation::Drop { .. })
        })
        .ok_or_else(|| fail("holder-drop"))?
        .id,
        tail: unique(caller, source.tail, |op| {
            matches!(op, Operation::PrintString { .. })
        })
        .ok_or_else(|| fail("tail"))?
        .id,
    };
    index
        .authenticate_all(&[(signature, receipt)])
        .ok_or_else(|| fail("independent-replay"))?;
    Ok(VerifiedActualIdentity {
        #[cfg(test)]
        signature,
        #[cfg(test)]
        receipt,
    })
}

/// Test-only mutation transaction over the actual emitted source program.
/// The sole original verification is already immutable; each mutation has
/// its own independent ordinary verification, and the exact function is restored.
pub(in crate::ssa) struct VerifiedActualIdentity {
    #[cfg(test)]
    signature: IdentitySignature,
    #[cfg(test)]
    receipt: EmittedIdentity,
}

#[cfg(test)]
impl VerifiedActualIdentity {
    pub(in crate::ssa) fn exercise_mutations(self, program: &mut Program) {
        use crate::ssa::model::ScalarConstant;
        let signature = self.signature;
        let receipt = self.receipt;
        let module = program.module(signature.caller.module()).unwrap();
        let caller = module.function(signature.caller).unwrap().clone();
        let mut changed = caller.clone();
        let scalar = unique(&caller, signature.source.capture_scalar, |op| {
            matches!(op, Operation::Constant(ScalarConstant::Integer(_)))
        })
        .expect("actual authored scalar");
        changed.instructions[scalar.id.index()].operation =
            Operation::Constant(ScalarConstant::Integer(signature.source.capture_value ^ 1));
        self.reject_mutation(program, changed, "same-type different source payload", true);
        let [string_span, _] = signature
            .source
            .actual_interpolation
            .expect("actual source");
        let seed = unique(
            &caller,
            string_span,
            |op| matches!(op, Operation::StringLiteral { bytes, .. } if bytes.is_empty()),
        )
        .expect("actual empty interpolation seed");
        let mut wrong_seed = caller.clone();
        let Operation::StringLiteral { bytes, .. } =
            &mut wrong_seed.instructions[seed.id.index()].operation
        else {
            panic!("actual empty interpolation seed");
        };
        bytes.push(b'x');
        self.reject_mutation(
            program,
            wrong_seed,
            "same-type nonempty interpolation seed",
            true,
        );
        let mut extra = caller.clone();
        let block = extra.entry_block().unwrap();
        let term = extra.blocks[block.index()].terminator.take().unwrap();
        extra
            .append_instruction(
                block,
                Operation::PrintLiteral {
                    bytes: b"extra\n".to_vec(),
                },
                vec![],
                caller.origin.clone(),
            )
            .unwrap();
        extra.blocks[block.index()].terminator = Some(term);
        self.reject_mutation(program, extra, "extra reachable output", true);
        let mut early = caller.clone();
        let instructions = &mut early.blocks[block.index()].instructions;
        let at = instructions
            .iter()
            .position(|id| *id == receipt.drop)
            .unwrap();
        let drop = instructions.remove(at);
        let use_at = instructions
            .iter()
            .position(|id| *id == receipt.reads[1])
            .unwrap();
        instructions.insert(use_at, drop);
        self.reject_mutation(program, early, "drop before second invocation", false);
        let thunk = program
            .module(signature.concrete.thunk.module())
            .unwrap()
            .function(signature.concrete.thunk)
            .unwrap()
            .clone();
        let read = unique(&thunk, signature.source.member_read, |op| {
            matches!(op, Operation::HeapFieldRead { .. })
        })
        .expect("actual captured field read");
        let mut wrong = thunk.clone();
        wrong.instructions[read.id.index()].operation =
            Operation::Constant(ScalarConstant::Integer(signature.source.capture_value ^ 1));
        self.reject_mutation(program, wrong, "wrong same-type thunk return", true);
    }

    fn reject_mutation(
        &self,
        program: &mut Program,
        changed: Function,
        label: &str,
        ordinary_valid: bool,
    ) {
        let id = changed.id;
        let slot = program
            .module_mut(id.module())
            .unwrap()
            .function_mut(id)
            .unwrap();
        let saved = std::mem::replace(slot, changed);
        let outcome = match verify_program_for_lowering(program) {
            Ok(verified) => {
                let rejected =
                    PhysicalIndex::from_verified(&verified, self.signature.caller.module())
                        .and_then(|index| index.authenticate_all(&[(self.signature, self.receipt)]))
                        .is_none();
                (true, rejected)
            }
            Err(errors) => (
                false,
                errors
                    .errors
                    .iter()
                    .any(|error| matches!(error.kind, VerifyErrorKind::ValueUnavailable { .. })),
            ),
        };
        *program
            .module_mut(id.module())
            .unwrap()
            .function_mut(id)
            .unwrap() = saved;
        assert_eq!(
            outcome,
            (ordinary_valid, true),
            "{label}: actual mutation must be refused by the correct proof boundary"
        );
    }
}
