//! Copy primitives must publish independent valid String owners and reject invalid storage input.
use crate::test_support::diagnostics::{assert_diagnostic, assert_eq_diagnostic};
mod nullable_return;

use super::{model::*, unit_lower_test_support as support};
use lang_frontend::{
    name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
};

fn lower_probe(body: &str) -> (Program, FunctionId) {
    let mut sources = SourceMap::new();
    let source = format!("package koven.text\nfun probe(): Unit {{ {body} }}");
    let (text_id, text) = support::parsed(&mut sources, "text.ko", &source);
    let (app_id, app) = support::parsed(
        &mut sources,
        "app.ko",
        "package app\nimport koven.text.probe\nfun main(): Unit { probe() }",
    );
    let inputs = [
        SourceUnitInput::new("std", "koven/text/text.ko", text_id, &text),
        SourceUnitInput::new("app", "app/Main.ko", app_id, &app),
    ];
    let (environment, mut types) = standard_environments();
    types.authorize_text_source(&sources, text_id).unwrap();
    let (names, typed, owned) = support::analyze(&sources, &inputs, &environment, &types);
    let result = super::unit_lower::lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types,
        &typed,
        &owned,
        support::declaration(&names, "app", "main"),
    )
    .unwrap();
    super::verify::verify_program(&result.0).unwrap();
    result
}

#[test]
fn text_copies_own_their_bytes_and_keep_input_storage_alive() {
    let (program, entry) = lower_probe(
        r#"
        val bytes = Array<UByte>(3, { index -> if (index == 0) 195u else if (index == 1) 169u else 0u })
        val text = textCopyBytes(bytes)
        val slice = textCopySlice(text, 0, 2)
        println(slice)
        println(text)
        if (bytes.size != 3) { error("array consumed") }
        println(textCopyBytes(Array<UByte>(0, { index -> 0u })))
        println(textCopySlice("é", 2, 2))
    "#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let run =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[2, 1, 0]);
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"\xc3\xa9\n\xc3\xa9\0\n\n\n");
}

#[test]
fn text_copy_primitives_abort_before_publishing_invalid_strings() {
    use std::os::unix::process::ExitStatusExt;
    for (body, message, source_allocations) in [
        (
            "println(textCopyBytes(Array<UByte>(1, { index -> 128u })))",
            "invalid UTF-8",
            1,
        ),
        (
            "println(textCopySlice(\"é\", -1, 0))",
            "invalid byte range",
            0,
        ),
        (
            "println(textCopySlice(\"é\", 0, 3))",
            "invalid byte range",
            0,
        ),
        (
            "println(textCopySlice(\"é\", 2, 1))",
            "invalid byte range",
            0,
        ),
        (
            "println(textCopySlice(\"é\", 1, 1))",
            "not a scalar boundary",
            0,
        ),
        (
            "println(textCopySlice(\"é\", 0, 1))",
            "not a scalar boundary",
            0,
        ),
        (
            "println(textCopySlice(\"é\", 1, 2))",
            "not a scalar boundary",
            0,
        ),
    ] {
        let (program, entry) = lower_probe(body);
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(
            &llvm,
            source_allocations,
        );
        assert_eq_diagnostic!(run.status.signal(), Some(6), "{body}: {run:?}");
        assert_diagnostic!(
            String::from_utf8_lossy(&run.stderr).contains(message),
            "{body}: {run:?}"
        );
    }
}

fn lower_public_text_program(source: &str) -> (Program, FunctionId) {
    try_lower_public_text_program(source)
        .unwrap_or_else(|error| panic!("public text lowering: {error:?}; source={source}"))
}

fn try_lower_public_text_program(
    source: &str,
) -> Result<(Program, FunctionId), super::LoweringError> {
    let mut sources = SourceMap::new();
    let (result_id, result) = support::parsed(
        &mut sources,
        "result.ko",
        include_str!("../../../lang-std/koven/core/result.ko"),
    );
    let (text_id, text) = support::parsed(
        &mut sources,
        "text.ko",
        include_str!("../../../lang-std/koven/text/text.ko"),
    );
    let (app_id, app) = support::parsed(&mut sources, "app.ko", source);
    let (mut names, mut types) = standard_environments();
    let mut display_descriptors = Vec::new();
    lang_frontend::analysis::append_builtin_display(
        &mut sources,
        &mut display_descriptors,
        &mut names,
        "std",
    )
    .unwrap();
    let display_id = display_descriptors[0].source_id();
    let display_lexed = lang_frontend::lexer::lex(&sources, display_id).unwrap();
    let display = lang_frontend::parser::parse_file(&sources, &display_lexed).unwrap();
    let inputs = [
        SourceUnitInput::new("std", "koven/core/result.ko", result_id, &result),
        SourceUnitInput::new("std", "koven/core/display.ko", display_id, &display),
        SourceUnitInput::new("std", "koven/text/text.ko", text_id, &text),
        SourceUnitInput::new("app", "app/Main.ko", app_id, &app),
    ];
    names.authorize_builtin_source(&sources, result_id).unwrap();
    types.authorize_text_source(&sources, text_id).unwrap();
    let (names, typed, owned) = support::analyze(&sources, &inputs, &names, &types);
    super::unit_lower::lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types,
        &typed,
        &owned,
        support::declaration(&names, "app", "main"),
    )
}

#[test]
fn public_text_field_receiver_cleanup_and_result_storage_are_counted() {
    let source = r#"package app
import koven.text.*
class Holder(val text: String)
fun field(flag: Boolean): Unit {
    val holder = Holder("field".clone())
    val joined = (holder.text).checkedPlus(if (flag) { "!" } else { "?" })
    if (joined != null) { println(joined) }
    println(holder.text)
}
fun transfer(flag: Boolean): Result<String, TextError> {
    val result = "early".sliceBytes(0, 5)
    if (flag) { return result }
    return result
}
fun transferred(flag: Boolean): Unit {
    val result = transfer(flag)
    when (result) {
        is Ok -> println(result.success)
        is Err -> error("transfer failed")
    }
}
fun main(): Unit {
    field(true)
    field(false)
    transferred(true)
    transferred(false)
    val results = Array<Result<String, TextError>>(2, { index -> "stored".sliceBytes(0, 6) })
    if (results.size != 2) { error("container size") }
    println("container")
}
"#;
    let (program, entry) = lower_public_text_program(source);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // Two field owners + two class allocations + two joined strings, two returned
    // strings, one array and two stored strings: every live pointer must be freed once.
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 11);
    crate::native_tests::boxed_enum_tests::assert_success(
        &run,
        b"field!\nfield\nfield?\nfield\nearly\nearly\ncontainer\n",
    );
}

#[test]
fn public_text_field_receiver_preserves_sibling_replacement_owners() {
    let source = r#"package app
import koven.text.checkedPlus
class Holder(val text: String, var other: String)
fun main(): Unit {
    val holder = Holder("field".clone(), "old".clone())
    val joined = holder.text.checkedPlus(replace(&holder.other, "new".clone()))
    if (joined != null) { println(joined) }
    println(holder.text)
    println(holder.other)
}
"#;
    let (program, entry) = lower_public_text_program(source);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // Holder, two original fields, replacement and joined bytes each retain one owner.
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 5);
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"fieldold\nfield\nnew\n");
}

#[test]
fn public_text_field_receiver_releases_its_loan_on_argument_return() {
    let source = r#"package app
import koven.text.checkedPlus
class Holder(val text: String)
fun field(stop: Boolean): Unit {
    val holder = Holder("field".clone())
    val joined = holder.text.checkedPlus(if (stop) { println("stop"); return } else { "!" })
    if (joined != null) { println(joined) }
    println(holder.text)
}
fun main(): Unit {
    field(true)
    field(false)
}
"#;
    let (program, entry) = lower_public_text_program(source);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // Both calls own a field and holder; only the completed call allocates a join.
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 5);
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"stop\nfield!\nfield\n");
}

#[test]
fn public_text_receiver_prefixes_preserve_named_temporary_and_incoming_owners() {
    let (program, entry) = lower_public_text_program(
        r#"package app
import koven.text.checkedPlus
fun named(stop: Boolean): Unit {
    val input = "named".clone()
    val joined = input.checkedPlus(if (stop) { println("named-stop"); return } else { "!" })
    if (joined != null) { println(joined) }
    println(input)
}
fun temporary(stop: Boolean): Unit {
    val joined = "temporary".clone().checkedPlus(if (stop) { println("temporary-stop"); return } else { "!" })
    if (joined != null) { println(joined) }
}
fun incoming(input: String, stop: Boolean): Unit {
    val joined = input.checkedPlus(if (stop) { println("incoming-stop"); return } else { "!" })
    if (joined != null) { println(joined) }
    println(input)
}
fun main(): Unit {
    named(true)
    named(false)
    temporary(true)
    temporary(false)
    val source = "incoming".clone()
    incoming(source, true)
    println(source)
    incoming(source, false)
    println(source)
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // Named and temporary pairs allocate three each; the incoming pair shares
    // its caller's clone and allocates just one completed join.
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 8);
    crate::native_tests::boxed_enum_tests::assert_success(&run,
        b"named-stop\nnamed!\nnamed\ntemporary-stop\ntemporary!\nincoming-stop\nincoming\nincoming!\nincoming\nincoming\n");
}

#[test]
fn public_text_nullable_result_remains_a_text_receiver() {
    let (program, entry) = lower_public_text_program(
        r#"
package app
import koven.text.checkedPlus
import koven.text.byteLength
fun main(): Unit {
    val joined = "a".checkedPlus("b")
    var length = 0
    var groupedLength = 0
    if (joined != null) {
        length = joined.byteLength()
        groupedLength = (joined).byteLength()
        println(joined)
    }
    if (length != 2 || groupedLength != 2) { error("bad length") }
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 1);
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"ab\n");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn public_text_nullable_receiver_last_use_retires_the_payload_view() {
    let (program, entry) = lower_public_text_program(
        r#"
package app
import koven.text.checkedPlus
import koven.text.byteLength
fun main(): Unit {
    val joined = "a".checkedPlus("b")
    var length = 0
    if (joined != null) { length = joined.byteLength() }
    if (length != 2) { error("bad length") }
    println("ok")
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 1);
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"ok\n");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn public_text_nullable_receivers_return_independent_owned_results() {
    let (program, entry) = lower_public_text_program(
        r#"package app
import koven.text.checkedPlus
import koven.text.toBytes
import koven.text.sliceBytes
import koven.text.TextError
fun bytes(): Unit {
    val joined = "a".checkedPlus("b")
    var size = 0
    if (joined != null) {
        val copy = joined.toBytes()
        size = copy.size
    }
    if (size != 2) { error("bad byte copy") }
}
fun slice(): Unit {
    val joined = "a".checkedPlus("b")
    if (joined != null) {
        val copy = joined.sliceBytes(0, 1)
        when (copy) {
            is Ok -> println(copy.success)
            is Err -> error("bad slice")
        }
    }
}
fun again(): String? {
    val joined = "a".checkedPlus("b")
    if (joined != null) {
        val copy = joined.checkedPlus("!")
        return copy
    }
    return null
}
fun main(): Unit {
    bytes()
    slice()
    val copy = again()
    if (copy != null) { println(copy) }
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // Each call creates its joined input and one independent result owner.
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 6);
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"a\nab!\n");
}

#[test]
fn public_text_incoming_borrow_survives_nullable_payload_reads() {
    let (program, entry) = lower_public_text_program(
        r#"package app
import koven.text.checkedPlus
fun observe(input: String): Unit {
    val joined = input.checkedPlus("!")
    if (joined != null) { println(joined); println((joined)) } else { println("null") }
    if (joined == null) { println("absent") } else { println(joined) }
    println(input)
}
fun main(): Unit {
    val input = "input".clone()
    observe(input)
    println(input)
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // The caller's clone outlives the independent joined copy in the callee.
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 2);
    crate::native_tests::boxed_enum_tests::assert_success(
        &run,
        b"input!\ninput!\ninput!\ninput\ninput\n",
    );
}

#[test]
fn public_text_nullable_value_if_merges_owned_results_and_null() {
    let (program, entry) = lower_public_text_program(
        r#"package app
import koven.text.checkedPlus
fun observe(input: String, present: Boolean): Unit {
    val joined = if (present) { input.checkedPlus("!") } else {
        val discarded = "discarded".clone()
        println(discarded)
        ((null))
    }
    if (joined != null) { println(joined) } else { println("null") }
    println(input)
}
fun main(): Unit {
    val input = "input".clone()
    observe(input, true)
    observe(input, false)
    println(input)
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 3);
    crate::native_tests::boxed_enum_tests::assert_success(
        &run,
        b"input!\ninput\ndiscarded\nnull\ninput\ninput\n",
    );
}

#[test]
fn public_text_nullable_control_results_transfer_each_owner_once() {
    let (program, entry) = lower_public_text_program(
        r#"package app
import koven.text.checkedPlus
fun choose(input: String, flag: Boolean): String? {
    val first = input.checkedPlus("1")
    val second = input.checkedPlus("2")
    return if (flag) { first } else { second }
}
fun chooseWhen(input: String, flag: Boolean): String? {
    val first = input.checkedPlus("3")
    val second = input.checkedPlus("4")
    return when (flag) { true -> first; false -> second }
}
fun early(input: String, flag: Boolean): String? {
    val local = input.checkedPlus("?")
    val result: String? = if (flag) { return local } else { null }
    return result
}
fun show(own value: String?): Unit {
    if (value != null) { println(value) } else { println("null") }
}
fun main(): Unit {
    val input = "input".clone()
    show(choose(input, true))
    show(choose(input, false))
    show(chooseWhen(input, true))
    show(chooseWhen(input, false))
    show(early(input, true))
    show(early(input, false))
    println(input)
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // One caller owner, eight alternatives (selected or discarded), and two early results.
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 11);
    crate::native_tests::boxed_enum_tests::assert_success(
        &run,
        b"input1\ninput2\ninput3\ninput4\ninput?\nnull\ninput\n",
    );
}

#[test]
fn public_text_nullable_when_wraps_strings_and_preserves_null_prefix_exits() {
    let (program, entry) = lower_public_text_program(
        r#"package app
fun observe(input: String, present: Boolean, stop: Boolean): Unit {
    val text = when {
        present -> input.clone()
        else -> {
            val discarded = "discarded".clone()
            println(discarded)
            if (stop) { return }
            ((null))
        }
    }
    if (text != null) { println(text) } else { println("null") }
    println(input)
}
fun main(): Unit {
    val input = "input".clone()
    observe(input, true, false)
    observe(input, false, false)
    observe(input, false, true)
    println(input)
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 4);
    crate::native_tests::boxed_enum_tests::assert_success(
        &run,
        b"input\ninput\ndiscarded\nnull\ninput\ndiscarded\ninput\n",
    );
}

#[test]
fn public_text_nested_null_controls_use_the_outer_nullable_result() {
    let (program, entry) = lower_public_text_program(
        r#"package app
import koven.text.checkedPlus
fun mark(value: Boolean): Boolean { println("condition"); return value }
fun observe(input: String, present: Boolean, side: Boolean): Unit {
    val text = if (present) { input.checkedPlus("!") } else {
        (if (mark(side)) {
            val local = "left".clone()
            println(local)
            ((null))
        } else {
            val local = "right".clone()
            println(local)
            null
        })
    }
    if (text != null) { println(text) } else { println("null") }
    println(input)
}
fun main(): Unit {
    val input = "input".clone()
    observe(input, true, false)
    observe(input, false, true)
    observe(input, false, false)
    println(input)
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 4);
    crate::native_tests::boxed_enum_tests::assert_success(
        &run,
        b"input!\ninput\ncondition\nleft\nnull\ninput\ncondition\nright\nnull\ninput\ninput\n",
    );
}

#[test]
fn public_text_nested_null_when_controls_preserve_prefix_returns() {
    let (program, entry) = lower_public_text_program(
        r#"package app
import koven.text.checkedPlus
fun mark(value: Boolean): Boolean { println("condition"); return value }
fun observe(input: String, present: Boolean, side: Boolean, stop: Boolean): Unit {
    val text = when (present) {
        true -> input.checkedPlus("!")
        false -> when {
            mark(side) -> {
                if (stop) { println("stop"); return }
                when (side) { true, false -> ((null)) }
            }
            else -> {
                val local = "tail".clone()
                println(local)
                if (mark(stop)) { null } else { null }
            }
        }
    }
    if (text != null) { println(text) } else { println("null") }
    println(input)
}
fun main(): Unit {
    val input = "input".clone()
    observe(input, true, false, false)
    observe(input, false, true, false)
    observe(input, false, true, true)
    observe(input, false, false, false)
    observe(input, false, false, true)
    println(input)
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 4);
    crate::native_tests::boxed_enum_tests::assert_success(&run,
        b"input!\ninput\ncondition\nnull\ninput\ncondition\nstop\ncondition\ntail\ncondition\nnull\ninput\ncondition\ntail\ncondition\nnull\ninput\ninput\n");
}

#[test]
fn public_text_incoming_borrow_crosses_nullable_null_and_source_call_edges() {
    let (program, entry) = lower_public_text_program(
        r#"package app
fun read(value: String): Unit { println(value) }
fun observe(input: String, own value: String?, flag: Boolean): Unit {
    if (flag) { println("flag") }
    if (value != null) { read(value); println((value)) } else { println("null") }
    if (value == null) { println("absent") } else { read(value) }
    println(input)
}
fun main(): Unit {
    val input = "input".clone()
    observe(input, "value".clone(), true)
    println(input)
    observe(input, null, false)
    println(input)
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 2);
    crate::native_tests::boxed_enum_tests::assert_success(
        &run,
        b"flag\nvalue\nvalue\nvalue\ninput\ninput\nnull\nabsent\ninput\ninput\n",
    );
}

#[test]
fn public_text_receiver_prefixes_end_field_loans_before_break_and_continue_cleanup() {
    let (program, entry) = lower_public_text_program(
        r#"package app
import koven.text.checkedPlus
class Holder(val text: String)
fun exercise(stop: Boolean, again: Boolean): Unit {
    var once = true
    while (once) {
        once = false
        val holder = Holder("loop".clone())
        val joined = holder.text.checkedPlus(if (stop) {
            if (again) { continue } else { break }
        } else { "!" })
        println("completed")
        println(holder.text)
    }
    println("tail")
}
fun main(): Unit {
    exercise(true, true)
    exercise(true, false)
    exercise(false, true)
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // Three holders and field clones, but only the ordinary path allocates a join.
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 7);
    crate::native_tests::boxed_enum_tests::assert_success(
        &run,
        b"tail\ntail\ncompleted\nloop\ntail\n",
    );
}

#[test]
fn public_text_receiver_prefixes_retire_receiver_and_prior_argument_on_return() {
    let (program, entry) = lower_public_text_program(
        r#"package app
import koven.text.*
class Holder(val text: String)
fun first(): Int { println("first"); return 0 }
fun slice(stop: Boolean): Unit {
    val holder = Holder("slice".clone())
    val part = holder.text.sliceBytes(first(), if (stop) { println("slice-stop"); return } else { 5 })
    when (part) {
        is Ok -> println(part.success)
        is Err -> error("slice failed")
    }
    println(holder.text)
}
fun main(): Unit { slice(true); slice(false) }
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // Receiver storage survives first(), but only the completed call copies the slice.
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 5);
    crate::native_tests::boxed_enum_tests::assert_success(
        &run,
        b"first\nslice-stop\nfirst\nslice\nslice\n",
    );
}

#[test]
fn public_decode_result_borrows_payload_and_releases_independent_copy() {
    let (program, entry) = lower_public_text_program(
        r#"package app
import koven.text.decodeUtf8
fun main(): Unit {
    val bytes = Array<UByte>(3, { index -> if (index == 0) 195u else if (index == 1) 169u else 0u })
    val decoded = decodeUtf8(bytes)
    when (decoded) {
        is Ok -> println(decoded.success)
        is Err -> error("valid UTF-8 rejected")
    }
    if (bytes.size != 3) { error("input array consumed") }
}"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let run =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[1, 0]);
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"\xc3\xa9\0\n");
}

#[test]
fn public_text_error_returns_release_temporary_inputs_without_success_allocations() {
    let (program, entry) = lower_public_text_program(
        r#"package app
import koven.text.*
fun invalidBytes(): Result<String, TextError> {
    val bytes = "A".clone().toBytes()
    bytes[0] = 255u
    return decodeUtf8(bytes)
}
fun invalidSlice(): Result<String, TextError> {
    return "é".clone().sliceBytes(1, 2)
}
fun main(): Unit {
    val decoded = invalidBytes()
    when (decoded) {
        is Ok -> error("invalid bytes accepted")
        is Err -> {
            val problem = decoded.error
            when (problem) {
                is TextError.InvalidUtf8 -> {
                    if (problem.offset != 0) { error("wrong offset") }
                    println("decode error")
                }
                else -> error("wrong decode error")
            }
        }
    }
    val sliced = invalidSlice()
    when (sliced) {
        is Ok -> error("invalid boundary accepted")
        is Err -> {
            val problem = sliced.error
            when (problem) {
                is TextError.NotScalarBoundary -> println("slice error")
                else -> error("wrong slice error")
            }
        }
    }
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // Two temporary String clones and one byte array; neither Err may allocate
    // a successful String payload, and returning Err must release every input.
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 3);
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"decode error\nslice error\n");
}

#[test]
fn public_text_mixed_results_release_only_the_success_payload() {
    let (program, entry) = lower_public_text_program(
        r#"package app
import koven.text.*
fun main(): Unit {
    val results = Array<Result<String, TextError>>(2, { index ->
        if (index == 0) { "é".clone().sliceBytes(0, 2) }
        else { "é".clone().sliceBytes(1, 2) }
    })
    if (results.size != 2) { error("wrong size") }
    println("mixed results")
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // One array, two temporary receiver clones, and only one successful slice.
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 4);
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"mixed results\n");
}

#[test]
fn public_text_copies_survive_source_drop_and_input_mutation() {
    use std::{fs, process::Command};
    let (program, entry) = lower_public_text_program(
        r#"package app
import koven.text.*
fun bytes(): Array<UByte> {
    val source = "Aé\0".clone()
    val data = source.toBytes()
    data[0] = 88u
    println(source)
    return data
}
fun main(): Unit {
    val data = bytes()
    val decoded = decodeUtf8(data)
    data[0] = 89u
    when (decoded) {
        is Ok -> println(decoded.success)
        is Err -> error("copy failed")
    }
    val after = decodeUtf8(data)
    when (after) {
        is Ok -> println(after.success)
        is Err -> error("mutated input failed")
    }
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let directory = crate::native_tests::TestDirectory::create();
    let ir = directory.join("copy.ll");
    let counter = directory.join("counter.c");
    let executable = directory.join("copy");
    crate::native_tests::boxed_enum_tests::write_counted_allocations(&llvm, 4, None, &ir, &counter);
    // Allocation 0 is the source clone, 1 its byte copy, and 2 the first decoded
    // String. Relative free order alone cannot prove the source died before decode.
    let guard = "assert(allocations < EXPECTED_ALLOCATIONS);";
    let code = fs::read_to_string(&counter).unwrap();
    assert_eq!(code.matches(guard).count(), 1);
    fs::write(&counter, code.replace(guard,
        "assert(allocations < EXPECTED_ALLOCATIONS); if (allocations == 2) assert(live[0] == 0 && live[1] != 0);"
    )).unwrap();
    let linked = Command::new(crate::test_support::ir_clang())
        .arg(&ir)
        .arg(&counter)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(linked.status.success(), "{linked:?}");
    let run = Command::new(executable).output().unwrap();
    crate::native_tests::boxed_enum_tests::assert_success(
        &run,
        b"A\xc3\xa9\0\nX\xc3\xa9\0\nY\xc3\xa9\0\n",
    );
}

#[test]
fn public_text_temporary_decode_results_allow_tag_only_early_returns() {
    let (program, entry) = lower_public_text_program(
        r#"package app
import koven.text.*
fun temporaryArray(valid: Boolean): Int {
    val decoded = decodeUtf8(Array<UByte>(1, { index -> if (valid) { 65u } else { 255u } }))
    when ((decoded)) {
        is Ok -> return 1
        is Err -> return 0
    }
}
fun partial(valid: Boolean): Int {
    val decoded = decodeUtf8(Array<UByte>(1, { index -> if (valid) { 65u } else { 255u } }))
    when ((decoded)) { !is Err -> return 1 }
    return 0
}
fun main(): Unit {
    if (partial(false) != 0) { error("unmatched tag must fall through") }
    if (partial(true) != 1) { error("negated tag must match") }
    if (temporaryArray(false) != 0) { error("temporary invalid bytes accepted") }
    if (temporaryArray(true) != 1) { error("temporary valid bytes rejected") }
    println("temporary decode")
}
"#,
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // Four temporary arrays and two successful String copies; both match and
    // normal unmatched continuations must retire the correct payload once.
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 6);
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"temporary decode\n");
}

#[test]
fn public_text_sibling_replace_rebinds_loans_and_cleans_argument_return() {
    let source = r#"package app
import koven.text.checkedPlus
class Holder(val text: String, var other: String)
fun inspect(stop: Boolean): Unit {
    val holder = Holder("field".clone(), "old".clone())
    val joined = holder.text.checkedPlus(replace(&holder.other,
        if (stop) { println("stop"); return } else { "new".clone() }))
    if (joined != null) { println(joined) }
    println(holder.text)
    println(holder.other)
}
fun main(): Unit { inspect(true); inspect(false) }
"#;
    let (program, entry) = lower_public_text_program(source);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // The early path drops both original fields and parent after cancelling both loans.
    // The normal path also owns replacement and joined bytes after CFG rebinding.
    let run = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 8);
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"stop\nfieldold\nfield\nnew\n");
}
