//! SPEC-0918：受信 `thread(...)` 调用点（ADR-0045 第 1 层：按具体闭包单态化）。
//!
//! 前端只给授权 `koven.concurrent` 源中 `thread` 声明的第 0 形参标记跨线程 effect，
//! 因此“目标为源码声明且存在跨线程实参”唯一确定该调用点。lowering 不实例化 `thread`
//! 的函数体，而是在调用点对实参闭包直接生成 `ThreadSpawn`。
use lang_frontend::type_checking::{UnitCallDescriptor, UnitCallTarget};

/// 返回受信 `thread` 调用中闭包实参在源码实参列表中的位置；其他调用返回 `None`。
pub(crate) fn thread_spawn_argument(call: &UnitCallDescriptor) -> Option<usize> {
    if !matches!(call.target(), UnitCallTarget::Declaration(_)) {
        return None;
    }
    call.arguments()
        .iter()
        .find(|argument| argument.crosses_thread())
        .map(|argument| argument.argument_index())
}
