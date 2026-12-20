//! Authenticate the existing physical carrier, not a second ownership ABI.
use super::*;
use crate::ssa::model::{ClosureCaptureOperand, Definition, InstructionId};

mod ingress;
pub(super) use ingress::DirectIngressIndex;

fn sole_unit_owner<'a>(
    module: &Module,
    function: &'a Function,
) -> Option<(EntityId, &'a [crate::ssa::model::InstructionId])> {
    let [block] = function.blocks.as_slice() else {
        return None;
    };
    let [owner] = block.parameters.as_slice() else {
        return None;
    };
    if function.receiver.is_some()
        || function.borrow_return.is_some()
        || function.carrier_return.is_some()
        || function.never_returns
        || !function.return_types.is_empty()
        || !is_carrier(module, function, *owner)
        || !block.terminator.as_ref().is_some_and(|term| {
            term.abort.is_none()
                && matches!(&term.kind, TerminatorKind::Return { values } if values.is_empty())
        })
    {
        return None;
    }
    Some((*owner, &block.instructions))
}

pub(super) fn exact_forward(
    module: &Module,
    relay: &Function,
    ingress_index: &DirectIngressIndex,
) -> Option<(ValueId, InstructionId)> {
    let (relay_owner, operations) = sole_unit_owner(module, relay)?;
    let EntityId::Value(owner) = relay_owner else {
        return None;
    };
    let [operation] = operations else {
        return None;
    };
    let forward = relay.instruction(*operation)?;
    let Operation::DirectCall {
        callee,
        receiver: None,
        arguments,
    } = &forward.operation
    else {
        return None;
    };
    if *callee == relay.id()
        || relay.instructions.len() != 1
        || !forward.results.is_empty()
        || arguments.as_slice() != [relay_owner]
    {
        return None;
    }
    let terminal = module.function(*callee)?;
    let (terminal_owner, operations) = sole_unit_owner(module, terminal)?;
    let EntityId::Value(terminal_value) = terminal_owner else {
        return None;
    };
    let (invoke, drop, unit) = match operations {
        [invoke, drop] => (*invoke, *drop, None),
        [invoke, drop, unit] => (*invoke, *drop, Some(*unit)),
        _ => return None,
    };
    let invoke = terminal.instruction(invoke)?;
    let drop = terminal.instruction(drop)?;
    if let Some(unit) = unit {
        let unit = terminal.instruction(unit)?;
        // `val used = callback()` binds an inert Unit after cleanup.
        // It is not an extra use of the carrier or a new terminal effect.
        let [result @ EntityId::Value(_)] = unit.results.as_slice() else {
            return None;
        };
        if !matches!(
            unit.operation,
            Operation::Constant(crate::ssa::model::ScalarConstant::Unit)
        ) || !matches!(terminal.entity(*result).map(|entity| entity.ty),
                Some(EntityType::Value(ty)) if module.type_kind(ty) == Some(&SsaTypeKind::Unit))
        {
            return None;
        }
    }
    if terminal.instructions.len() != operations.len()
        || !invoke.results.is_empty()
        || !drop.results.is_empty()
        || !matches!(&invoke.operation, Operation::CallableInvoke { callable, arguments }
            if *callable == terminal_value && arguments.is_empty())
        || !matches!(drop.operation, Operation::Drop { owner } if owner == terminal_value)
        || relay.entity(relay_owner)?.ty != terminal.entity(terminal_owner)?.ty
    {
        return None;
    }
    let terminal_input = ingress_index.unique(*callee)?;
    if terminal_input.call != *operation || terminal_input.caller != relay.id() {
        return None;
    }
    let relay_input = ingress_index.unique(relay.id())?;
    let driver = module.function(relay_input.caller)?;
    if driver.id() == relay.id() || driver.id() == *callee {
        return None;
    }
    let ingress = driver.instruction(relay_input.call)?;
    let Operation::DirectCall { arguments, .. } = &ingress.operation else {
        return None;
    };
    let [packed] = arguments.as_slice() else {
        return None;
    };
    let packed_entity = driver.entity(*packed)?;
    let Definition::InstructionResult {
        instruction: pack_id,
        ..
    } = packed_entity.definition
    else {
        return None;
    };
    let pack = driver.instruction(pack_id)?;
    if relay_input.preceding != Some(pack_id)
        || !packed_ingress_matches(
            module,
            driver,
            PackedIngress {
                pack: pack_id,
                call: ingress.id,
                callee: relay.id(),
                owner: *packed,
                formal: relay_owner,
                ordinal: 0,
            },
        )
    {
        return None;
    }
    let Operation::PackScopedOwningCallable { payload } = pack.operation else {
        return None;
    };
    let payload_entity = driver.entity(EntityId::Value(payload))?;
    let (
        EntityType::Value(layout),
        Definition::InstructionResult {
            instruction: formation,
            ..
        },
    ) = (payload_entity.ty, payload_entity.definition)
    else {
        return None;
    };
    let formation = driver.instruction(formation)?;
    let Operation::ClosureConstruct {
        closure,
        captures: captured,
        thunk,
    } = &formation.operation
    else {
        return None;
    };
    let [ClosureCaptureOperand::Owned(snapshot)] = captured.as_slice() else {
        return None;
    };
    if *closure != layout || formation.results.as_slice() != [EntityId::Value(payload)] {
        return None;
    }
    let Some(SsaTypeKind::ConcreteClosure { captures, .. }) = module.type_kind(layout) else {
        return None;
    };
    let [capture] = captures.as_slice() else {
        return None;
    };
    let origin = driver.scoped_snapshot_origins.get(&formation.id)?;
    if origin.ingress != ingress.id
        || origin.call_span != ingress.origin.span()
        || origin.call_span != pack.origin.span()
        || origin.relay != relay.id()
        || origin.terminal != *callee
        || origin.thunk != *thunk
    {
        return None;
    }
    let Definition::InstructionResult {
        instruction,
        index: 0,
    } = driver
        .entity(EntityId::Value(origin.initializer))?
        .definition
    else {
        return None;
    };
    let initializer = driver.instruction(instruction)?;
    (verify_pack(module, driver, payload, &[packed_entity.ty])
        && *snapshot == origin.initializer
        && initializer.origin.span() == origin.span
        && initializer.results.as_slice() == [EntityId::Value(origin.initializer)]
        && matches!(&initializer.operation,
            Operation::DirectCall { callee, receiver: None, arguments }
                if *callee == origin.callee && arguments.is_empty())
        && capture.mode == ClosureCaptureMode::Owned
        && driver.entity(EntityId::Value(*snapshot))?.ty == EntityType::Value(capture.ty)
        && module.type_kind(capture.ty)
            == Some(&SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            }))
    .then_some((owner, *operation))
}
