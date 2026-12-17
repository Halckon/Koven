//! Authenticate an explicit consuming receiver for a conditional cleanup edge.

use super::{
    AdmissionIndex, Checker, NormalResourceMove, OnceCell, UnitExpressionId, UnitSymbolId,
};
use crate::ownership_checking::compilation_unit::prepared_partial_resource::valid_result_receiver_argument;
use crate::{
    ownership_checking::{UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget},
    type_checking::{
        BuiltinType, ParameterMode, UnitCallReceiverOrigin, UnitCallTarget, UnitCallableTarget,
    },
};

// A receiver Move is independently authenticated: the explicit whole owner is
// the delivered operand, not a fabricated positional value-delivery fact.
pub(super) fn observe_normal_resource_receiver_move(
    checker: &Checker<'_>,
    receiver_index: &OnceCell<AdmissionIndex>,
    call: UnitExpressionId,
    root: UnitSymbolId,
    propagation: Option<UnitExpressionId>,
) -> Option<NormalResourceMove> {
    checked_receiver_move(
        checker,
        receiver_index,
        call,
        root,
        propagation.map_or(ReceiverExit::Unit, ReceiverExit::Propagate),
    )
}

enum ReceiverExit {
    Unit,
    Propagate(UnitExpressionId),
    BoundResult,
}

/// Binding, not propagating: the ordinary declaration owns the complete Result.
pub(in super::super) fn observe_bound_receiver_move(
    checker: &Checker<'_>,
    receiver_index: &OnceCell<AdmissionIndex>,
    call: UnitExpressionId,
    root: UnitSymbolId,
) -> Option<NormalResourceMove> {
    checked_receiver_move(
        checker,
        receiver_index,
        call,
        root,
        ReceiverExit::BoundResult,
    )
}

fn checked_receiver_move(
    checker: &Checker<'_>,
    receiver_index: &OnceCell<AdmissionIndex>,
    call: UnitExpressionId,
    root: UnitSymbolId,
    exit: ReceiverExit,
) -> Option<NormalResourceMove> {
    if !checker.diagnostics.is_empty()
        || call.source_unit() != checker.source_unit
        || root.source_unit() != checker.source_unit
        || checker.call_dispatch.get(&call) != Some(&true)
        || !checker.entered_calls.contains(&call)
    {
        return None;
    }
    let typed = checker.typed;
    let descriptor = typed.call(call)?;
    let UnitCallTarget::Symbol(member) = descriptor.target() else {
        return None;
    };
    let receiver = descriptor.receiver()?;
    let UnitCallReceiverOrigin::Expression(argument) = receiver.origin() else {
        return None;
    };
    let result_contract = match exit {
        ReceiverExit::BoundResult => {
            let crate::type_checking::UnitTypeKind::Nominal {
                declaration,
                arguments,
            } = typed.types().get(descriptor.return_type())?
            else {
                return None;
            };
            descriptor.arguments().is_empty()
                && *declaration == checker.names.builtin_result_declaration()?
                && matches!(arguments.as_slice(), [ok, _] if Some(*ok) == typed.types().builtin(BuiltinType::Unit))
        }
        ReceiverExit::Propagate(id) => typed.result_propagation(id).is_some_and(|row| {
            row.operand() == call
                && descriptor.return_type() == row.operand_carrier()
                && valid_result_receiver_argument(typed, descriptor)
        }),
        ReceiverExit::Unit => {
            descriptor.arguments().is_empty()
                && Some(descriptor.return_type()) == typed.types().builtin(BuiltinType::Unit)
        }
    };
    if descriptor.expression() != call
        || !result_contract
        || descriptor.aborts()
        || argument.source_unit() != checker.source_unit
        || receiver.mode() != ParameterMode::Value
        || receiver.is_qualified_super()
        || Some(receiver.ty()) != typed.symbol_type(root)
        || typed.is_resource_type(receiver.ty()) != Some(true)
    {
        return None;
    }
    let [ordinal] = AdmissionIndex::get(receiver_index, checker)
        .receivers
        .get(&call)?
        .as_slice()
    else {
        return None;
    };
    let fact = checker.receiver_facts.get(*ordinal)?;
    if fact.call() != call
        || fact.source() != receiver.origin()
        || fact.receiver_type() != receiver.ty()
        || fact.kind() != UnitReceiverOwnershipKind::Move
        || !matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
            if place.is_root() && place.root() == root)
    {
        return None;
    }
    Some(NormalResourceMove {
        call,
        argument,
        target: UnitCallableTarget::Symbol(member),
        root,
    })
}
