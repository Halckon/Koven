use super::*;

#[test]
fn loop_carried_nullable_closure_can_be_taken_called_and_replaced() {
    use lang_frontend::ownership_checking::{DropPoint, IterationCleanupAction};

    // flags 为 [true, false] 时：第一轮保存环境；第二轮先形成新环境，
    // 再调用旧环境并补回 saved。
    // 不能因为同一静态 lambda 同时存在多个实例而拒绝合法源码。
    let (sources, parsed, owned) = checked(
        "fun read(xs: List<Int>) {}
fun <T> none(): T? { return null }
fun run(flags: List<Boolean>, xs: List<Int>, ys: List<Int>) {
    var saved = none<move () -> Unit>()
    for (flag in flags) {
        val chosen: () -> Unit = if (flag) ({ read(xs) }) else ({ read(ys) })
        val current: move () -> Unit = move {
            val inner: move () -> Unit = move { val used = chosen() }
            val used = inner()
        }
        if (flag) { saved = current } else {
            val old = saved!!
            block { val used = old() }
            saved = current
        }
    }
}",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    let old_call = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| (sources.slice(node.span()) == Ok("old()")).then_some(id))
        .unwrap();
    let old_owner = owned
        .drops()
        .iter()
        .find(|fact| {
            fact.point() == DropPoint::CallReturn(old_call)
                && fact.owner().is_some()
                && sources.slice(fact.value_origin()) == Ok("old")
        })
        .expect("the extracted old value needs a return-point cleanup")
        .owner();
    let old_drops = owned
        .drops()
        .iter()
        .filter(|fact| fact.owner() == old_owner)
        .collect::<Vec<_>>();
    assert_eq!(
        old_drops.len(),
        1,
        "the old owner must not also be released before or after its call: {old_drops:?}"
    );
    assert!(owned.cleanup_steps().iter().any(|(point, action)| {
        *point == DropPoint::CallEntry(old_call)
            && matches!(action, IterationCleanupAction::PassClosureEnvironment { callee, closure: None }
                if Some(*callee) == old_owner)
    }), "the stable evaluated old value must provide the called environment");
}
