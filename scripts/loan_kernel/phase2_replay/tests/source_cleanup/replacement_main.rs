//! 直接从 main 的实际调用顺序恢复有条件和无条件的资源覆盖。
use super::cleanup_input;
use std::path::Path;

const SOURCE: &str = include_str!("../../../differential_cases/cleanup-live-replacement.ko");
const STDOUT: &str = include_str!("../../../differential_cases/cleanup-live-replacement.stdout");

fn output(source: &str) -> Result<String, String> {
    let sites =
        cleanup_input::replacement_main_output_literals(source, Path::new("Main.ko"), "replaceIf")?;
    let mut text = String::new();
    for site in sites {
        text.push_str(&source[site.start + 1..site.end - 1]);
        text.push('\n');
    }
    Ok(text)
}

#[test]
fn the_real_main_matches_the_frozen_full_replacement_output() {
    assert_eq!(output(SOURCE).unwrap(), STDOUT);
}

#[test]
fn a_repeated_straight_line_caller_runs_at_each_actual_call_site() {
    let source = SOURCE[..SOURCE.find("fun main").unwrap()].to_owned()
        + r#"
fun visit(flag: Boolean): Unit { println("unused overload") }
private fun visit(): Unit { val item = Resource("released"); println("visit"); return }
fun main(): Unit { visit(); replaceIf(false); println("between"); visit() }
"#;
    assert_eq!(
        output(&source).unwrap(),
        "visit\nreleased\njoin\nsibling\nold\nbetween\nvisit\nreleased\n"
    );
}

#[test]
fn the_same_print_text_from_different_entry_sites_preserves_source_identity() {
    let source = SOURCE[..SOURCE.find("fun main").unwrap()].to_owned()
        + r#"
fun visit(): Unit { println("重") }
fun main(): Unit { println("重"); visit(); visit(); println("重") }
"#;
    let sites: Vec<_> = source
        .match_indices("\"重\"")
        .map(|(start, _)| start)
        .collect();
    let printed =
        cleanup_input::replacement_main_output_literals(&source, Path::new("Main.ko"), "replaceIf")
            .unwrap();
    assert_eq!(
        printed.iter().map(|span| span.start).collect::<Vec<_>>(),
        [sites[1], sites[0], sites[0], sites[2]]
    );
}

#[test]
fn the_entry_refuses_an_unmodeled_body_or_non_unit_zero_argument_result() {
    for body in [
        "fun other(): Unit { other() }",
        "fun other(): Int { return 3 }",
    ] {
        let source = SOURCE[..SOURCE.find("fun main").unwrap()].to_owned()
            + body
            + "\nfun main(): Unit { other() }";
        super::host::with_source(&source, |_, _, _| Ok(())).unwrap();
        assert!(output(&source).is_err());
    }
}
