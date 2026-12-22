//! Real normal exit of two independently witnessed resource columns.
use super::*;

#[test]
fn two_conditional_resource_columns_keep_the_shared_lexical_exit_order() {
    let directory = Directory::new();
    let source = r#"
class Guard(val label: String) { deinit() { println(this.label) } }
fun sink(own item: Guard): Unit { println("consume") }
fun work(take: Boolean): Unit {
    val first = Guard("first")
    val sentinel = Guard("sentinel")
    val second = Guard("second")
    if (take) {
        sink(first)
        sink(second)
    } else {
        println("retain")
    }
    println("join")
    return
}
fun main(): Unit {
    work(false)
    work(true)
}
"#;
    directory.write("two-columns.ko", source);
    let observed = directory.invoke("human", &["run", "two-columns.ko"]);
    assert_output(
        &observed,
        0,
        concat!(
            "retain
join
second
sentinel
first
",
            "consume
first
consume
second
join
sentinel
",
        ),
        "",
    );

    // Separate flags are not the same control, even when two owners eventually
    // disappear. No flat owner count grants this proof.
    let independent = source
        .replace(
            "fun work(take: Boolean)",
            "fun work(take: Boolean, other: Boolean)",
        )
        .replace("sink(second)", "if (other) { sink(second) }")
        .replace("work(false)", "work(false, false)")
        .replace("work(true)", "work(true, true)");
    directory.write("independent-columns.ko", &independent);
    let denied = directory.invoke("human", &["check", "independent-columns.ko"]);
    assert_output(
        &denied,
        2,
        "",
        "error: check failed: ownership analysis contains deferred codegen facts
",
    );
    directory.assert_no_temporaries();
}

#[test]
fn complementary_conditional_resource_columns_keep_the_shared_lexical_exit_order() {
    let directory = Directory::new();
    let source = r#"
class Guard(val label: String) { deinit() { println(this.label) } }
fun sink(own item: Guard): Unit { println("consume") }
fun work(takeFirst: Boolean): Unit {
    val first = Guard("first")
    val sentinel = Guard("sentinel")
    val second = Guard("second")
    if (takeFirst) { sink(first) } else { sink(second) }
    println("join")
    return
}
fun main(): Unit {
    work(false)
    work(true)
}
"#;
    for (name, authored, expected) in [
        (
            "complementary-columns.ko",
            source.to_owned(),
            "consume\nsecond\njoin\nsentinel\nfirst\nconsume\nfirst\njoin\nsecond\nsentinel\n",
        ),
        (
            "complementary-columns-mirrored.ko",
            source.replace(
                "sink(first) } else { sink(second)",
                "sink(second) } else { sink(first)",
            ),
            "consume\nfirst\njoin\nsecond\nsentinel\nconsume\nsecond\njoin\nsentinel\nfirst\n",
        ),
    ] {
        directory.write(name, &authored);
        let observed = directory.invoke("human", &["run", name]);
        assert_output(&observed, 0, expected, "");
    }
    directory.assert_no_temporaries();
}

#[test]
fn sequential_conditional_resource_columns_keep_independent_edges_and_exit_order() {
    let directory = Directory::new();
    // The two consuming branches intentionally have opposite polarities.
    let source = r#"
class Guard(val label: String) { deinit() { println(this.label) } }
fun sink(own item: Guard): Unit { println("consume") }
fun work(takeFirst: Boolean, keepSecond: Boolean): Unit {
    val first = Guard("first")
    val sentinel = Guard("sentinel")
    val second = Guard("second")
    if (takeFirst) { sink(first) } else { println("retain-first") }
    if (keepSecond) { println("retain-second") } else { sink(second) }
    println("join")
    return
}
fun main(): Unit {
    work(false, true)
    work(true, true)
    work(false, false)
    work(true, false)
}
"#;
    directory.write("sequential-columns.ko", source);
    let observed = directory.invoke("human", &["run", "sequential-columns.ko"]);
    assert_output(
        &observed,
        0,
        concat!(
            "retain-first\nretain-second\njoin\nsecond\nsentinel\nfirst\n",
            "consume\nfirst\nretain-second\njoin\nsecond\nsentinel\n",
            "retain-first\nconsume\nsecond\njoin\nsentinel\nfirst\n",
            "consume\nfirst\nconsume\nsecond\njoin\nsentinel\n",
        ),
        "",
    );

    // The accepted sequence must be authenticated by two distinct source formals.
    let correlated = source.replace("if (keepSecond)", "if (takeFirst)");
    assert_ne!(correlated, source);
    directory.write("correlated-columns.ko", &correlated);
    let denied = directory.invoke("human", &["check", "correlated-columns.ko"]);
    assert_output(
        &denied,
        2,
        "",
        "error: check failed: ownership analysis contains deferred codegen facts\n",
    );
    directory.assert_no_temporaries();
}

#[test]
fn fresh_conditional_resource_retires_each_iteration_before_its_actual_backedge() {
    let directory = Directory::new();
    let source = r#"
class Guard(val label: String) { deinit() { println(this.label) } }
fun sink(own arg: Guard): Unit { println("transfer") }
fun work(count: Int): Unit {
    var i = 0
    var take = true
    while (i < count) {
        val item = Guard("drop ${i}")
        if (take) { sink(item) } else { println("retain") }
        println("tail")
        take = !take
        i = i + 1
    }
    println("done")
}
fun main(): Unit {
    work(0)
    work(1)
    work(2)
    work(4)
}
"#;
    directory.write("fresh-loop-resource.ko", source);
    let checked = directory.invoke("human", &["check", "fresh-loop-resource.ko"]);
    assert_output(&checked, 0, "", "");
    let actual = directory.invoke("human", &["run", "fresh-loop-resource.ko"]);
    assert_output(
        &actual,
        0,
        concat!(
            "done\n",
            "transfer\ndrop 0\ntail\ndone\n",
            "transfer\ndrop 0\ntail\nretain\ntail\ndrop 1\ndone\n",
            "transfer\ndrop 0\ntail\nretain\ntail\ndrop 1\ntransfer\ndrop 2\ntail\nretain\ntail\ndrop 3\ndone\n",
        ),
        "",
    );
    let moved = source.replace("println(\"tail\")", "sink(item)");
    assert_ne!(moved, source);
    directory.write("fresh-loop-double-move.ko", &moved);
    let denied = directory.invoke("human", &["check", "fresh-loop-double-move.ko"]);
    assert_eq!(denied.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&denied.stderr).contains("error[L0131]"));
    // Advance the loop state before the guard. The taken edge skips the
    // tail marker but still destroys its retained owner.
    let jump = source.replace(
        "println(\"tail\")\n        take = !take\n        i = i + 1",
        "take = !take\n        i = i + 1\n        if (i == 2) { continue }\n        println(\"tail\")",
    );
    assert_ne!(jump, source);
    directory.write("fresh-loop-jump.ko", &jump);
    let checked = directory.invoke("human", &["check", "fresh-loop-jump.ko"]);
    assert_output(&checked, 0, "", "");
    let actual = directory.invoke("human", &["run", "fresh-loop-jump.ko"]);
    assert_output(
        &actual,
        0,
        concat!(
            "done\n",
            "transfer\ndrop 0\ntail\ndone\n",
            "transfer\ndrop 0\ntail\nretain\ndrop 1\ndone\n",
            "transfer\ndrop 0\ntail\nretain\ndrop 1\ntransfer\ndrop 2\ntail\nretain\ntail\ndrop 3\ndone\n",
        ),
        "",
    );
    // A checked write confined to the taken arm can add a CFG edge. The
    // bounded same-block transfer proof must not admit that body.
    let branch_write = source.replace(
        "println(\"tail\")",
        "if (i == 1) { i = i + 1; continue }; println(\"tail\")",
    );
    assert_ne!(branch_write, source);
    directory.write("fresh-loop-branch-write.ko", &branch_write);
    let denied = directory.invoke("human", &["check", "fresh-loop-branch-write.ko"]);
    assert_output(
        &denied,
        2,
        "",
        "error: check failed: ownership analysis contains deferred codegen facts\n",
    );
    directory.assert_no_temporaries();
}
