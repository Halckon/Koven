use super::verify_borrowed_receiver_with_output;

#[test]
fn sole_imported_value_call_uses_the_same_per_site_authority() {
    let source = "class Node { fun touch(own x: Int): Int = x }\nfun run(node: Node): Unit { node.touch(1) }";
    verify_borrowed_receiver_with_output(source, &[("touch", "1")], true, b"");
}

#[test]
fn ordinary_two_imported_shared_calls_forward_one_int_literal_without_local_retirement() {
    let source = r#"class Node { fun touch(own x: Int): Int { if (x == 7) { println("touch") }; return x }; fun other(): Int { println("other"); return 2 } }
fun run(node: Node): Unit { node.touch(7); node.other() }"#;
    verify_borrowed_receiver_with_output(
        source,
        &[("touch", "7"), ("other", "")],
        true,
        b"touch\nother\n",
    );

    let reverse = source.replace("node.touch(7); node.other()", "node.other(); node.touch(7)");
    assert_ne!(reverse, source);
    verify_borrowed_receiver_with_output(
        &reverse,
        &[("other", ""), ("touch", "7")],
        true,
        b"other\ntouch\n",
    );
}

#[test]
fn ordinary_two_imported_shared_calls_forward_two_int_literals_without_local_retirement() {
    let source = r#"class Node { fun touch(own x: Int): Int { if (x == 7) { println("touch") }; return x }; fun other(own y: Int): Int { if (y == 9) { println("other") }; return y } }
fun run(node: Node): Unit { node.touch(7); node.other(9) }"#;
    verify_borrowed_receiver_with_output(
        source,
        &[("touch", "7"), ("other", "9")],
        true,
        b"touch\nother\n",
    );
}

#[test]
fn ordinary_mixed_imported_sequence_proves_each_positional_value_at_its_call_site() {
    let source = r#"class Node { fun touch(own x: Int): Int { if (x == 7) { println("first") }; if (x == 9) { println("last") }; return x }; fun other(): Int { println("middle"); return 2 } }
fun run(node: Node): Unit { node.touch(7); node.other(); node.other(); node.touch(9) }"#;
    verify_borrowed_receiver_with_output(
        source,
        &[("touch", "7"), ("other", ""), ("other", ""), ("touch", "9")],
        true,
        b"first\nmiddle\nmiddle\nlast\n",
    );

    let named = source.replace("node.touch(9)", "node.touch(x = 9)");
    assert_ne!(named, source);
    verify_borrowed_receiver_with_output(
        &named,
        &[
            ("touch", "7"),
            ("other", ""),
            ("other", ""),
            ("touch", "x = 9"),
        ],
        false,
        b"first\nmiddle\nmiddle\nlast\n",
    );
}

#[test]
fn imported_shared_sequence_consumes_the_actual_direct_int_call_result() {
    let source = r#"class Node { fun touch(own x: Int): Int { if (x == 7) { println("touch") }; return x }; fun other(): Int { println("other"); return 2 } }
fun next(): Int { println("next"); return 7 }
fun run(node: Node): Unit { node.other(); node.touch(next()); node.other() }"#;
    verify_borrowed_receiver_with_output(
        source,
        &[("other", ""), ("touch", "next()"), ("other", "")],
        true,
        b"other\nnext\ntouch\nother\n",
    );
}
