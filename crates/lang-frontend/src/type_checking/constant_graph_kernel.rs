//! F6 第五十片：`type_checking/constant_graph` 零分配共享纯内核。
//!
//! 将 Kosaraju 强连通分量（SCC）输出过滤谓词与短路自环检测抽离为纯函数，保留严格短路求值
//! （当 `include_acyclic` 或 `component_len > 1` 成立时不扫描邻接表），由生产 `constant_graph.rs`
//! 与 Kani harness 直接共享。

/// 无堆分配短路自环检测：遇首个等于 `root` 的后继即刻返回 `true`。
#[inline]
pub(crate) fn has_self_loop(root: usize, successors: &[usize]) -> bool {
    let mut index = 0;
    while index < successors.len() {
        if successors[index] == root {
            return true;
        }
        index += 1;
    }
    false
}

/// 判定 Kosaraju SCC 分量是否应当输出（严格短路）：
/// 若 `include_acyclic` 为真或 `component_len > 1`，直接返回 `true` 且不调用 `check_self_loop`；
/// 否则仅当 `component_len == 1`（或调用方传入 `check_self_loop()` 为真）时输出自环分量。
#[inline]
pub(crate) fn should_emit_scc_component_by(
    include_acyclic: bool,
    component_len: usize,
    check_self_loop: impl FnOnce() -> bool,
) -> bool {
    include_acyclic || component_len > 1 || check_self_loop()
}
