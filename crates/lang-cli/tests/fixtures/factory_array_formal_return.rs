//! Shared public-entry and Unit source; only the returned place changes.

pub(crate) fn cases() -> [(&'static str, String); 2] {
    let formal = include_str!("factory-array-formal-return/main.ko");
    assert_eq!(formal.matches("return mode").count(), 1);
    assert_eq!(formal.matches("f(9) == 9").count(), 1);
    let element = formal
        .replace("return mode", "return item")
        .replace("f(9) == 9", "f(9) == 8");
    [("element", element), ("formal", formal.to_owned())]
}
