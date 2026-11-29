//! Effect check for each actual scoped pack, after independent typed-SSA verification.
//! No universal "must return" claim, unwind ABI, or LLVM nounwind attribute:
//! PrintString may take the compiler-bound process-fatal write-failure path.
//! A pack must bind the selected concrete formation and caller to this proof.

use crate::ssa::model::{
    ClosureCaptureMode, Definition, EntityId, EntityType, Function, FunctionId, LoanKind, Module,
    Operation, ScalarConstant, SsaTypeKind, TerminatorKind, ValueId,
};
use std::collections::BTreeSet;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ScopedEffectError {
    NoPack,
    UnboundConcreteProducer,
    UncertifiedThunk(FunctionId),
    CyclicCaller(FunctionId),
}

pub(crate) fn certify_source_packs(module: &Module) -> Result<(), ScopedEffectError> {
    let mut found = false;
    let mut checked_thunks = BTreeSet::new();
    for caller in &module.functions {
        let mut has_pack = false;
        for instruction in &caller.instructions {
            let Operation::PackScopedOwningCallable { payload } = instruction.operation else {
                continue;
            };
            found = true;
            has_pack = true;
            let Some(thunk) = source_thunk(module, caller, payload) else {
                return Err(ScopedEffectError::UnboundConcreteProducer);
            };
            if checked_thunks.insert(thunk.id())
                && !finite_thunk_has_no_recoverable_exit(module, thunk)
            {
                return Err(ScopedEffectError::UncertifiedThunk(thunk.id()));
            }
        }
        if has_pack && !acyclic(caller) {
            return Err(ScopedEffectError::CyclicCaller(caller.id()));
        }
    }
    if found {
        Ok(())
    } else {
        Err(ScopedEffectError::NoPack)
    }
}

// Do not guess by layout or inspect an arbitrary thunk declaration. Require
// this exact verified SSA value's own concrete construction, with no phi,
// parameter entry, address injection or opaque expression in between.
fn source_thunk<'a>(
    module: &'a Module,
    caller: &Function,
    payload: ValueId,
) -> Option<&'a Function> {
    let data = caller.entity(EntityId::Value(payload))?;
    let (EntityType::Value(ty), Definition::InstructionResult { instruction, .. }) =
        (data.ty, data.definition)
    else {
        return None;
    };
    let Some(SsaTypeKind::ConcreteClosure {
        environment,
        captures,
        ..
    }) = module.type_kind(ty)
    else {
        return None;
    };
    if captures.is_empty()
        || captures.iter().any(|capture| {
            capture.mode != ClosureCaptureMode::Owned
                || module.type_kind(capture.ty) != Some(&SsaTypeKind::StringOwner)
        })
    {
        return None;
    }
    let formation = caller.instruction(instruction)?;
    let Operation::ClosureConstruct { closure, thunk, .. } = formation.operation else {
        return None;
    };
    if closure != ty || formation.results.as_slice() != [EntityId::Value(payload)] {
        return None;
    }
    let thunk = module.function(thunk)?;
    let [entry] = thunk.blocks.as_slice() else {
        return None;
    };
    let [env @ EntityId::Loan(_)] = entry.parameters.as_slice() else {
        return None;
    };
    (thunk.entity(*env)?.ty
        == EntityType::Loan {
            kind: LoanKind::Shared,
            target: *environment,
        })
    .then_some(thunk)
}

fn finite_thunk_has_no_recoverable_exit(module: &Module, thunk: &Function) -> bool {
    // source_thunk proved one block, one shared environment parameter.
    let entry = &thunk.blocks[0];
    let env = entry.parameters[0];
    if thunk.never_returns
        || thunk.receiver.is_some()
        || !thunk.return_types.is_empty()
        || thunk.borrow_return.is_some()
        || thunk.carrier_return.is_some()
        || !entry.terminator.as_ref().is_some_and(|term| {
            term.abort.is_none()
                && matches!(&term.kind,
                TerminatorKind::Return { values } if values.is_empty())
        })
    {
        return false;
    }
    let mut captured_string_loans = BTreeSet::new();
    for id in &entry.instructions {
        let Some(instruction) = thunk.instruction(*id) else {
            return false;
        };
        match instruction.operation {
            Operation::SharedFieldLoan { base, .. } if EntityId::Loan(base) == env => {}
            Operation::SharedReborrow { source } if captured_string_loans.contains(&source) => {}
            // This exact primitive has only the normal successor or fatal write
            // failure in RuntimeAbi; not a claim about arbitrary libc/FFI calls.
            Operation::PrintString { value } if captured_string_loans.contains(&value) => continue,
            Operation::BorrowEnd { loan } if captured_string_loans.remove(&loan) => continue,
            Operation::Constant(ScalarConstant::Unit) => continue,
            _ => return false,
        }
        let [result @ EntityId::Loan(loan)] = instruction.results.as_slice() else {
            return false;
        };
        if !matches!(thunk.entity(*result).map(|data| data.ty),
            Some(EntityType::Loan { kind: LoanKind::Shared, target })
            if module.type_kind(target) == Some(&SsaTypeKind::StringOwner))
            || !captured_string_loans.insert(*loan)
        {
            return false;
        }
    }
    captured_string_loans.is_empty()
}

fn acyclic(function: &Function) -> bool {
    // Called only following verifier success, so block targets are local and valid.
    let mut predecessors = vec![0usize; function.blocks.len()];
    let targets = |index: usize| {
        function.blocks[index]
            .terminator
            .as_ref()
            .unwrap()
            .kind
            .targets()
    };
    for index in 0..function.blocks.len() {
        for target in targets(index) {
            predecessors[target.index()] += 1;
        }
    }
    let mut ready = predecessors
        .iter()
        .enumerate()
        .filter_map(|(index, &count)| (count == 0).then_some(index))
        .collect::<Vec<_>>();
    let mut visited = 0;
    while let Some(index) = ready.pop() {
        visited += 1;
        for target in targets(index) {
            predecessors[target.index()] -= 1;
            if predecessors[target.index()] == 0 {
                ready.push(target.index());
            }
        }
    }
    visited == function.blocks.len()
}
