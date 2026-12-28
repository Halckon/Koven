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

// 保留原两臂和后续语句，让离线投影与原生执行只改变分支语法。
pub(super) fn as_when(source: &str) -> String {
    let (head, rest) = source.split_once("    if (flag) {").unwrap();
    let (arms, tail) = rest.split_once("\n    }\n").unwrap();
    let arms = arms
        .replace("    } else {", "    }\n    else -> {")
        .replace('\n', "\n    ");
    format!("{head}    when (flag) {{\n        true -> {{{arms}\n        }}\n    }}\n{tail}")
}
