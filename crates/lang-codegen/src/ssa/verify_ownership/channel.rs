//! SPEC-0919：channel 操作的所有权效果。端点只被借用（值须存活、借用须有效）；`send` 按值消费元素。
use super::*;
use crate::ssa::model::Origin;

pub(super) fn apply(
    module: &Module,
    function: &Function,
    instruction: &crate::ssa::model::Instruction,
    aliases: &AliasRoots,
    state: &mut BlockState,
    errors: &mut Vec<VerifyError>,
) {
    let location = VerifyLocation::Instruction(instruction.id);
    let origin = &instruction.origin;
    match &instruction.operation {
        Operation::ChannelSend { sender, value } => {
            require_endpoint(
                module,
                function,
                *sender,
                state,
                location.clone(),
                origin,
                errors,
            );
            consume_value(
                module,
                function,
                *value,
                aliases,
                state,
                &BTreeSet::new(),
                &BTreeSet::new(),
                location,
                origin,
                errors,
            );
        }
        Operation::SenderClone { sender: endpoint }
        | Operation::ChannelReceive { receiver: endpoint } => {
            require_endpoint(module, function, *endpoint, state, location, origin, errors);
        }
        _ => {}
    }
}

/// 端点是存活的值，或仍有效的借用。
fn require_endpoint(
    module: &Module,
    function: &Function,
    endpoint: EntityId,
    state: &BlockState,
    location: VerifyLocation,
    origin: &Origin,
    errors: &mut Vec<VerifyError>,
) {
    match endpoint {
        EntityId::Value(value) => {
            require_value(module, function, value, state, location, origin, errors);
        }
        EntityId::Loan(loan) => {
            if !state.loans.contains(&loan) {
                errors.push(error(
                    VerifyErrorKind::LoanInactive { loan },
                    location,
                    origin,
                ));
            }
        }
        EntityId::Place(_) => errors.push(error(
            VerifyErrorKind::OperationContract {
                reason: "channel endpoint cannot be a place",
            },
            location,
            origin,
        )),
    }
}
