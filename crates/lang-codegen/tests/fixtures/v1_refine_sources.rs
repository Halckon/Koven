//! Shared source variants for the native CLI behavior and SSA route tests.
const QUERY: &str = include_str!("../../../../conformance/programs/query_pipeline/main.ko");
const STACK: &str = include_str!("../../../../conformance/programs/linked_stack/main.ko");

fn substitute(source: &str, old: &str, new: &str) -> String {
    assert_eq!(source.matches(old).count(), 1);
    source.replacen(old, new, 1)
}

pub(crate) fn query_source() -> String {
    substitute(QUERY, "::isHigh", "isHigh")
}

/// SPEC-0910 起冻结源本身使用 while 守卫智能转换，不再需要替换。
pub(crate) fn stack_source() -> String {
    STACK.to_owned()
}
