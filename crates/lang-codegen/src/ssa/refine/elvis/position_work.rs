//! Elvis 位置搜索的访问次数：每个语句对同一目标只应搜索一次。
use std::cell::Cell;

thread_local! {
    static VISITS: Cell<Option<usize>> = const { Cell::new(None) };
}

pub(super) fn visit() {
    VISITS.with(|visits| visits.set(visits.get().map(|count| count + 1)));
}

/// 目标 Elvis 排在深嵌套之后，搜索必须走完整段嵌套才能找到它。同一子树若在一层里被搜索两次，
/// 次数会按深度翻倍；这里要求每加深一层，次数的增量不变。
#[test]
fn a_missed_elvis_position_is_searched_once_per_nesting_level() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::SymbolKind;

    let count = |depth: usize, argument: fn(&str) -> String| {
        let mut nested = String::from("\"w\"");
        for level in (1..=depth).rev() {
            nested = argument(&format!(
                "if (k > {level}) {{ val v{level} = {nested}\n v{level} }} else \"e\""
            ));
        }
        let source = format!(
            "fun f(k: Int): String? = if (k == 0) null else \"s\"\nfun id(own s: String): String = s\n\
             fun g(k: Int): String {{ val r = {nested}\n println(r)\n val q = f(k) ?: \"z\"\n return q }}"
        );
        let unit = UnitSource::analyze("elvis-position-work.ko", &source).unwrap();
        unit.assert_frontend_clean();
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                VISITS.with(|visits| visits.set(None));
            }
        }
        VISITS.with(|visits| assert!(visits.replace(Some(0)).is_none()));
        let _reset = Reset;
        unit.lower_entry(unit.declaration("g", SymbolKind::Function))
            .unwrap();
        VISITS.with(|visits| visits.get().unwrap())
    };
    for argument in [
        (|nested| format!("id({nested})")) as fn(&str) -> String,
        |nested| format!("id(\"<${{{nested}}}>\")"),
    ] {
        let [shallow, middle, deep] = [3, 6, 9].map(|depth| count(depth, argument));
        assert!(shallow > 0);
        assert_eq!(deep - middle, middle - shallow, "{shallow} {middle} {deep}");
    }
}
