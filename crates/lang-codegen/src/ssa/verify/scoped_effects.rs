//! Effect check for each actual scoped pack, after independent typed-SSA verification.
//! No universal "must return" claim, unwind ABI, or LLVM nounwind attribute:
//! PrintString may take the compiler-bound process-fatal write-failure path.
//! A pack must bind the selected concrete formation and caller to this proof.

use crate::ssa::model::{
    ClosureCaptureMode, Definition, EntityId, EntityType, Function, FunctionId, LoanKind, Module,
    Operation, ScalarConstant, SequentialContainerKind, SsaTypeId, SsaTypeKind, TerminatorKind,
    ValueId,
};
use std::collections::BTreeSet;
mod snapshot_interpolation;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ScopedEffectError {
    NoPack,
    UnboundConcreteProducer,
    UncertifiedThunk(FunctionId),
    CyclicCaller(FunctionId),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CaptureShape {
    Strings,
    List(SsaTypeId),
    CopyInt(SsaTypeId),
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
            let Some((thunk, capture)) = source_thunk(module, caller, payload) else {
                return Err(ScopedEffectError::UnboundConcreteProducer);
            };
            if checked_thunks.insert((thunk.id(), capture))
                && !match capture {
                    CaptureShape::List(list) => finite_owned_list_thunk(module, thunk, list),
                    CaptureShape::Strings => finite_thunk_has_no_recoverable_exit(module, thunk),
                    CaptureShape::CopyInt(int) => {
                        finite_copy_int_read(thunk, int)
                            || snapshot_interpolation::finite_interpolation(module, thunk, int)
                    }
                }
            {
                return Err(ScopedEffectError::UncertifiedThunk(thunk.id()));
            }
        }
        if has_pack && !acyclic(caller) {
            return Err(ScopedEffectError::CyclicCaller(caller.id()));
        }
    }
    if lang_codegen_kernel::scoped_effect_gate::is_source_packs_certified(found) {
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
) -> Option<(&'a Function, CaptureShape)> {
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
    let capture_shape = match captures.as_slice() {
        [capture]
            if capture.mode == ClosureCaptureMode::Owned
                && int_list(module, capture.ty)
                && (rhs_worker_abi(module, caller, capture.ty)
                    || super::scoped_owning_callable::nested_worker_signature(module, caller)) =>
        {
            CaptureShape::List(capture.ty)
        }
        [capture]
            if capture.mode == ClosureCaptureMode::Owned
                && module.type_kind(capture.ty)
                    == Some(&SsaTypeKind::Integer {
                        bits: 32,
                        signed: true,
                    }) =>
        {
            CaptureShape::CopyInt(capture.ty)
        }
        captures
            if !captures.is_empty()
                && captures.iter().all(|capture| {
                    capture.mode == ClosureCaptureMode::Owned
                        && module.type_kind(capture.ty) == Some(&SsaTypeKind::StringOwner)
                }) =>
        {
            CaptureShape::Strings
        }
        _ => return None,
    };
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
    .then_some((thunk, capture_shape))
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

// The only new thunk effect is reading the unique immutable snapshot.
/// There is no primitive output, allocation, helper call or rethrow on this path.
fn finite_copy_int_read(thunk: &Function, int: SsaTypeId) -> bool {
    if !single_unit_exit(thunk) {
        return false;
    }
    let entry = &thunk.blocks[0];
    let [EntityId::Loan(env)] = entry.parameters.as_slice() else {
        return false;
    };
    let mut field = None;
    let mut read = false;
    let mut retired = false;
    for id in &entry.instructions {
        let Some(inst) = thunk.instruction(*id) else {
            return false;
        };
        match inst.operation {
            Operation::SharedFieldLoan { base, field: 0 } if base == *env && field.is_none() => {
                let [entity @ EntityId::Loan(loan)] = inst.results.as_slice() else {
                    return false;
                };
                if thunk.entity(*entity).map(|data| data.ty)
                    != Some(EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: int,
                    })
                {
                    return false;
                }
                field = Some(*loan);
            }
            Operation::Read {
                source: crate::ssa::model::PlaceAccess::Loan(loan),
            } if field == Some(loan) && !read && !retired => {
                let [entity @ EntityId::Value(_)] = inst.results.as_slice() else {
                    return false;
                };
                if thunk.entity(*entity).map(|data| data.ty) != Some(EntityType::Value(int)) {
                    return false;
                }
                read = true;
            }
            Operation::BorrowEnd { loan }
                if field == Some(loan) && read && !retired && inst.results.is_empty() =>
            {
                retired = true;
            }
            Operation::Constant(ScalarConstant::Unit) => {}
            _ => return false,
        }
    }
    field.is_some() && read && retired
}

fn int_list(module: &Module, ty: SsaTypeId) -> bool {
    matches!(module.type_kind(ty),
        Some(SsaTypeKind::SequentialContainer { kind: SequentialContainerKind::List, element })
            if matches!(module.type_kind(*element), Some(SsaTypeKind::Integer { bits: 32, signed: true })))
}

fn rhs_worker_abi(module: &Module, caller: &Function, list: SsaTypeId) -> bool {
    // The full scoped verifier separately checks the exact two branches and
    // the single use of this local pack. Never bless an external caller pack
    // just because it happens to carry the same concrete List layout.
    let Some(entry) = caller.blocks.first() else {
        return false;
    };
    let [owner, callback, flag] = entry.parameters.as_slice() else {
        return false;
    };
    caller.entity(*owner).map(|e| e.ty) == Some(EntityType::Value(list))
        && matches!(caller.entity(*callback).map(|e| e.ty),
            Some(EntityType::Value(ty))
                if module.type_kind(ty) == Some(&SsaTypeKind::ScopedOwningCallable))
        && matches!(caller.entity(*flag).map(|e| e.ty),
            Some(EntityType::Loan { kind: LoanKind::Shared, target })
                if module.type_kind(target) == Some(&SsaTypeKind::Boolean))
}

fn single_unit_exit(function: &Function) -> bool {
    let [entry] = function.blocks.as_slice() else {
        return false;
    };
    let (has_abort, return_values_empty) = match entry.terminator.as_ref() {
        Some(term) => (
            term.abort.is_some(),
            matches!(&term.kind, TerminatorKind::Return { values } if values.is_empty()),
        ),
        None => (true, false),
    };
    lang_codegen_kernel::scoped_effect_gate::is_single_unit_exit_header(
        function.blocks.len(),
        function.never_returns,
        function.receiver.is_some(),
        function.return_types.is_empty(),
        function.borrow_return.is_some(),
        function.carrier_return.is_some(),
        has_abort,
        return_values_empty,
    )
}

fn finite_owned_list_thunk(module: &Module, thunk: &Function, list: SsaTypeId) -> bool {
    if !single_unit_exit(thunk) {
        return false;
    }
    let entry = &thunk.blocks[0];
    let env = entry.parameters[0];
    let list_loan = EntityType::Loan {
        kind: LoanKind::Shared,
        target: list,
    };
    let mut loans = Vec::new();
    let mut projected = false;
    let mut called = false;
    for id in &entry.instructions {
        let Some(i) = thunk.instruction(*id) else {
            return false;
        };
        match i.operation {
            Operation::SharedFieldLoan { base, field: 0 }
                if !projected && !called && EntityId::Loan(base) == env =>
            {
                projected = true;
            }
            Operation::SharedReborrow { source } if !called && loans.last() == Some(&source) => {}
            Operation::DirectCall {
                callee,
                receiver: None,
                ref arguments,
            } if !called
                && projected
                && arguments.len() == 1
                && loans
                    .last()
                    .is_some_and(|&loan| arguments[0] == EntityId::Loan(loan))
                && i.results.is_empty()
                && module
                    .function(callee)
                    .is_some_and(|reader| list_reader(reader, list_loan)) =>
            {
                called = true;
                continue;
            }
            Operation::BorrowEnd { loan } if called && loans.last() == Some(&loan) => {
                loans.pop();
                continue;
            }
            Operation::Constant(ScalarConstant::Unit) => continue,
            _ => return false,
        }
        let [result @ EntityId::Loan(loan)] = i.results.as_slice() else {
            return false;
        };
        if thunk.entity(*result).map(|entity| entity.ty) != Some(list_loan) {
            return false;
        }
        loans.push(*loan);
    }
    lang_codegen_kernel::scoped_effect_gate::is_finite_list_thunk_complete(called, loans.is_empty())
}

fn list_reader(reader: &Function, list_loan: EntityType) -> bool {
    if !single_unit_exit(reader) {
        return false;
    }
    let entry = &reader.blocks[0];
    let [list] = entry.parameters.as_slice() else {
        return false;
    };
    reader.entity(*list).map(|e| e.ty) == Some(list_loan)
        && entry.instructions.iter().all(|&id| {
            reader.instruction(id).is_some_and(|i| {
                // Direct checked scalar I/O has the existing process-fatal
                // write failure, not a recoverable exit or arbitrary callback.
                matches!(
                    i.operation,
                    Operation::Constant(ScalarConstant::Unit) | Operation::PrintLiteral { .. }
                )
            })
        })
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
    lang_codegen_kernel::scoped_effect_gate::is_acyclic_visit_complete(
        visited,
        function.blocks.len(),
    )
}
