//! Shared source variants for the native CLI behavior and SSA route tests.
const QUERY: &str = include_str!("../../../../conformance/programs/query_pipeline/main.ko");
const STACK: &str = include_str!("../../../../conformance/programs/linked_stack/main.ko");

/// 冻结原稿本身（含 `::isHigh` 函数引用）已经通过，不再替换。
pub(crate) fn query_source() -> String {
    QUERY.to_owned()
}

/// SPEC-0910 起冻结源本身使用 while 守卫智能转换，不再需要替换。
pub(crate) fn stack_source() -> String {
    STACK.to_owned()
}
