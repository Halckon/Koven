//! Authenticate the existing physical carrier, not a second ownership ABI.
use super::*;
use crate::ssa::model::{ClosureCaptureOperand, Definition, FunctionId};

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
) -> Option<(FunctionId, ValueId, crate::ssa::model::InstructionId)> {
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
    let incoming = |target: FunctionId| {
        module.functions.iter().flat_map(move |caller| {
            caller.instructions.iter().filter_map(move |instruction| {
                matches!(instruction.operation, Operation::DirectCall { callee, .. } if callee == target)
                    .then_some((caller, instruction))
            })
        })
    };
    let mut terminal_inputs = incoming(*callee);
    let (terminal_input, terminal_call) = terminal_inputs.next()?;
    if terminal_inputs.next().is_some()
        || terminal_input.id() != relay.id()
        || terminal_call.id != *operation
    {
        return None;
    }
    let mut relay_inputs = incoming(relay.id());
    let (driver, ingress) = relay_inputs.next()?;
    if relay_inputs.next().is_some() || driver.id() == relay.id() || driver.id() == *callee {
        return None;
    }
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
    if !driver
        .block(pack.block)?
        .instructions
        .windows(2)
        .any(|pair| pair == [pack_id, ingress.id])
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
        ..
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
    (verify_pack(module, driver, payload, &[packed_entity.ty])
        && capture.mode == ClosureCaptureMode::Owned
        && driver.entity(EntityId::Value(*snapshot))?.ty == EntityType::Value(capture.ty)
        && module.type_kind(capture.ty)
            == Some(&SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            }))
    .then_some((*callee, owner, *operation))
}
