//! L01 native output: same closed Float carrier, independent Int control.
use super::assert_both_native_entries;

fn check(bare: bool) {
    let (head, tail, zero) = if bare {
        ("loop", "if (i >= limit) { break }", "1.5f")
    } else {
        ("while (i < limit)", "", "0.0f")
    };
    let source = format!(
        r#"fun f(limit: Int, mode: Int): Float {{
    var i = 0
    var total = 0.0f
    {head} {{
        i = i + 1
        if (i == 2) {{ continue }}
        total = total + 1.5f
        if (mode == 2) {{ return total + 9.0f }}
        if (mode == 1) {{ break }}
        {tail}
    }}
    return total
}}
fun main(): Unit {{
    if (f(4, 1) == 1.5f) println("break") else println("bad-break")
    if (f(4, 2) == 10.5f) println("return") else println("bad-return")
    if (f(4, 0) == 4.5f) println("continue") else println("bad-continue")
    if (f(0, 0) == {zero}) println("zero-bound") else println("bad-bound")
}}
"#
    );
    assert_both_native_entries(&source, b"break\nreturn\ncontinue\nzero-bound\n");
}

#[test]
#[ignore = "L01 native Float while carrier acceptance on both ordinary entries"]
fn float_while_preserves_body_control_and_result_both_entries() {
    check(false);
}

#[test]
#[ignore = "L01 native Float bare loop carrier acceptance on both ordinary entries"]
fn float_bare_loop_preserves_body_control_and_result_both_entries() {
    check(true);
}

#[test]
#[ignore = "L01 Float32 per-operation rounding on the approved while body, both ordinary entries"]
fn float_while_rounds_each_carried_update_and_early_return_both_entries() {
    // This is the same f checked by the strict source-qualified SSA route
    // test. At 2^24, adding 1 is a halfway case and rounds back to 2^24 in
    // binary32. A binary64 accumulator narrowed only on return produces
    // 16777220 (three additions) or 16777218 (body and early-return add).
    let body = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-codegen/tests/fixtures/l01-float32-rounding.ko.in"
    ));
    let source = format!(
        r#"{body}
fun main(): Unit {{
    if (f(4, 0) == 16777216.0f) println("rounded-loop") else println("bad-loop")
    if (f(4, 2) == 16777216.0f) println("rounded-early") else println("bad-early")
}}
"#
    );
    assert_both_native_entries(&source, b"rounded-loop\nrounded-early\n");
}
