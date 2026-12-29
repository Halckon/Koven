use super::*;

// Distinct trip bounds and moved-edge Continue, with the same exact source
// as the LP-X04 sole-root actual route gate. These Project inputs split main.
#[test]
fn lp_x04_invariant_peer_retirement_on_zero_one_two_and_moved_edge() {
    assert_invariant_peer(false);
}

#[test]
fn lp_x04_invariant_peer_break_on_zero_one_two_and_moved_edge() {
    assert_invariant_peer(true);
}

fn assert_invariant_peer(is_break: bool) {
    const ORIGINAL: &str = include_str!(
        "../../../../../conformance/refine-extended/pending/lp01_three_same_round_roots.ko"
    );
    let inside = "        val older = Guard(\"older ${i}\")\n";
    let header = "    while (i < 4) {\n";
    let after = "    println(\"done\")\n";
    for fragment in [inside, header, after, "i >= 3"] {
        assert_eq!(ORIGINAL.matches(fragment).count(), 1);
    }
    let text = ORIGINAL
        .replace(inside, "")
        .replace(
            header,
            &format!("    val older = Guard(\"older ${{i}}\")\n{header}"),
        )
        .replace(after, &format!("    show(older)\n{after}"))
        .replace("i >= 3", "i == 3");
    let text = if is_break {
        text.replacen("continue", "break", 1)
    } else {
        text
    };
    let (body, main) = text.split_once("fun main(): Unit").unwrap();
    let entry = format!("fun main(): Unit{main}");
    const ZERO: &str = "callback\nolder 0\ndone\nolder 0\noutside\n";
    const FIRST: &str = "callback\ndrop 0\nfallthrough\npeer 0\ndrop 0\n";
    const SECOND: &str = "transfer\ndrop 1\njump\npeer 1\n";
    const THIRD: &str = "callback\ndrop 2\nfallthrough\npeer 2\ndrop 2\n";
    const FOURTH: &str = "transfer\ndrop 3\nfallthrough\npeer 3\n";
    for (end, guard, expected) in [
        (0, 3, ZERO.to_owned()),
        (1, 3, format!("{FIRST}{ZERO}")),
        (2, 2, format!("{FIRST}{SECOND}{ZERO}")),
        (
            4,
            2,
            if is_break {
                format!("{FIRST}{SECOND}{ZERO}")
            } else {
                format!("{FIRST}{SECOND}{THIRD}{FOURTH}{ZERO}")
            },
        ),
    ] {
        let variant = body
            .replace("i < 4", &format!("i < {end}"))
            .replace("i == 3", &format!("i == {guard}"));
        check_entries_with(&variant, &entry, &expected);
    }
}
