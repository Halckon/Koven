//! 先移动捕获根，再由另一条语句决定是否仍可走到选择点。
use super::{ESCAPE, REPEAT, compare, multiple_roots, unproven};

fn before(source: &str, root: &str, statement: &str) -> String {
    let body = source.replace(
        "val selected",
        &format!("take({root})\n    {statement}\n    val selected"),
    );
    format!("fun take(own x: Payload): Unit {{}}\n{body}")
}

#[test]
fn a_dead_choice_cannot_keep_single_or_multiple_captures_live() -> Result<(), String> {
    let multi = multiple_roots(REPEAT);
    for (source, root) in [(REPEAT, "a"), (&multi, "c"), (&multi, "a")] {
        // 后续语句若还引用了先前移出的根，正式检查可能另报 L0131，不能错报 L0135。
        let dead = before(source, root, "when { true -> return }");
        unproven(&dead, Some("L0131"))?;
        let without_read = source
            .lines()
            .filter(|line| !line.contains("owners "))
            .collect::<Vec<_>>()
            .join("\n");
        for exit in [
            "when { true -> return }",
            "when { true && true -> return }",
            "when { false || true -> return }",
            "when { left -> return; true -> return }",
            "val flag = when { true -> { return }; else -> left }",
            "if (left) { when { true -> return } } else { return }",
            "when { true -> { loop {} } }",
            r#"when { true -> error("stop") }"#,
            "loop { when { true -> return }; break }",
        ] {
            unproven(&before(&without_read, root, exit), None)?;
        }
    }
    Ok(())
}

#[test]
fn a_dead_choice_cannot_replace_an_escape_with_a_capture_conflict() -> Result<(), String> {
    for (source, root) in [(ESCAPE, "a"), (&multiple_roots(ESCAPE), "c")] {
        let input = before(source, root, "when { true -> return pure() }")
            .replace("fun escape(", "fun pure(): () -> Unit = { }\nfun probe(");
        unproven(&input, Some("L0137"))?;
    }
    Ok(())
}

#[test]
fn a_remaining_normal_exit_preserves_the_original_conflict() -> Result<(), String> {
    for (source, root) in [(REPEAT, "a"), (&multiple_roots(REPEAT), "c")] {
        for resumes in [
            "when { left -> return }",
            "val flag = when { left -> { return }; else -> left }",
            "if (left) { when { true -> return } }",
            "loop { when { left -> return }; break }",
            "while (left) { when { true -> return }; break }",
            "for (i in 0..3) { when { true -> return } }",
            "when { true -> { while (true) {} } }",
        ] {
            compare(&before(source, root, resumes), "probe", Some("L0135"))?;
        }
    }
    Ok(())
}
