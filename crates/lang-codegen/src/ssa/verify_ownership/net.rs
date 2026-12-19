//! SPEC-0927：`Operation::Net` 的所有权效果——`Close` 消费句柄，`LocalAddr` 的两个 loan 与 NET1
//! 各原语（`Accept`、`Read`、`Write`、`ShutdownWrite`、`PeerAddr`）、NET2（`SendTo`、`ReceiveFrom`）
//! 与 NET3（`WriteRange`、`ReadRange`、`SendToRange`、`Send`，以及 `Resolve` 的 String 与数组）的 loan
//! 与 SPEC-1034 的带时限形态（`AcceptTimed`、`ReadTimed`、`WriteTimed`、`ReceiveFromTimed`），以及
//! SPEC-1044 的 `SendToTimed`、`SendTimed`，SPEC-1045 的 `ResolveTimed`）
//! 在调用时必须活跃，其余操作数是标量。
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
    // 借用形态的原语：token 共享借用及字节数组借用在调用时都必须仍活跃。
    for loan in call.loans() {
        if !state.loans.contains(&loan) {
            errors.push(error(
                VerifyErrorKind::LoanInactive { loan },
                location.clone(),
                origin,
            ));
        }
    }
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
