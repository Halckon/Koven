//! K04 离线重放和原生测试共用同一份完整程序及分支变换。

pub(super) const SOURCE: &str = include_str!("branch.ko");
pub(super) const OVERWRITE: &str = r#"current = Resource("overwritten")"#;
pub(super) const REINIT: &str = r#"current = Resource("reinitialized")"#;

pub(super) fn branch(early: Option<&str>) -> String {
    match early {
        Some(stmt) => SOURCE.replace(stmt, &format!("{stmt}\n        return")),
        None => SOURCE.to_owned(),
    }
}

pub(super) fn deliver_at_join() -> String {
    SOURCE.replace(r#"println("join")"#, "consume(current)")
}
