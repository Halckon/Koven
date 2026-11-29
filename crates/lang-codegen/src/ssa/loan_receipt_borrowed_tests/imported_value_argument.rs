use super::verify_borrowed_receiver_with_output;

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
    verify_borrowed_receiver_with_output(
        &reverse,
        &[("other", ""), ("touch", "7")],
        false,
        b"other\ntouch\n",
    );

    let three = source.replace("node.other() }", "node.other(); node.other() }");
    verify_borrowed_receiver_with_output(
        &three,
        &[("touch", "7"), ("other", ""), ("other", "")],
        false,
        b"touch\nother\nother\n",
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
