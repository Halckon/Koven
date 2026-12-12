//! SPEC-0927：`Operation::Net` 的所有权效果——`Close` 消费句柄，其余操作数是标量。
use super::*;
use crate::ssa::model::Instruction;

pub(super) fn apply(
    module: &Module,
    function: &Function,
    instruction: &Instruction,
    aliases: &AliasRoots,
    state: &mut BlockState,
    errors: &mut Vec<VerifyError>,
) {
    let Operation::Net(call) = &instruction.operation else {
        return;
    };
    let location = VerifyLocation::Instruction(instruction.id);
    let origin = &instruction.origin;
    if let Some(handle) = call.consumed_handle() {
        consume_value(
            module,
            function,
            handle,
            aliases,
            state,
            &BTreeSet::new(),
            &BTreeSet::new(),
            location,
            origin,
            errors,
        );
    }
}
