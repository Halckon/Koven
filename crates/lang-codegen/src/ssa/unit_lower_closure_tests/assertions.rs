//! Exact SSA queries shared by the callable lowering tests.
use crate::ssa::model::{Function, Module, Operation, TerminatorKind, ValueId};

pub(super) fn function<'a>(module: &'a Module, name: &str) -> &'a Function {
    module
        .functions
        .iter()
        .find(|function| function.name.contains(name))
        .unwrap_or_else(|| panic!("reachable function {name} exists"))
}

pub(super) fn operation_count(function: &Function, predicate: fn(&Operation) -> bool) -> usize {
    function
        .instructions
        .iter()
        .filter(|instruction| predicate(&instruction.operation))
        .count()
}

pub(super) fn returned(function: &Function) -> &[ValueId] {
    function
        .blocks
        .iter()
        .find_map(
            |block| match block.terminator.as_ref().map(|term| &term.kind) {
                Some(TerminatorKind::Return { values }) => Some(values.as_slice()),
                _ => None,
            },
        )
        .expect("function returns")
}

pub(super) fn dropped(function: &Function) -> Vec<ValueId> {
    function
        .instructions
        .iter()
        .filter_map(|instruction| match instruction.operation {
            Operation::Drop { owner } => Some(owner),
            _ => None,
        })
        .collect()
}

pub(super) fn is_closure_construct(operation: &Operation) -> bool {
    matches!(operation, Operation::ClosureConstruct { .. })
}
pub(super) fn is_function_address(operation: &Operation) -> bool {
    matches!(operation, Operation::FunctionAddress { .. })
}
pub(super) fn is_callable_invoke(operation: &Operation) -> bool {
    matches!(operation, Operation::CallableInvoke { .. })
}
pub(super) fn is_shared_field_loan(operation: &Operation) -> bool {
    matches!(operation, Operation::SharedFieldLoan { .. })
}

pub(super) fn is_direct_call(operation: &Operation) -> bool {
    matches!(operation, Operation::DirectCall { .. })
}
pub(super) fn is_drop(operation: &Operation) -> bool {
    matches!(operation, Operation::Drop { .. })
}
pub(super) fn is_string_literal(operation: &Operation) -> bool {
    matches!(operation, Operation::StringLiteral { .. })
}
pub(super) fn is_string_concat(operation: &Operation) -> bool {
    matches!(operation, Operation::StringConcat { .. })
}
