use super::*;
use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;

const VARS_SOURCE: &str = "\
fun compute(a: Int, flag: Boolean): Int {
    val sum = a + 10
    val ratio = 2.5
    var current = a + 1
    val first = current
    current = a + 2
    val second = current
    if (flag) {
        return sum + second - first - 1
    }
    return a
}
fun entry() {
    val result = compute(32, true)
    println(\"${result}\")
}
";

const STRING_VARS_SOURCE: &str = "\
fun inspect(borrowStr: String, own ownStr: String): String {
    val literal = \"hi\"
    var dynamic = literal + \"!\"
    println(dynamic)
    dynamic = borrowStr + ownStr
    println(dynamic)
    return dynamic
}
fun entry() {
    val out = inspect(\"ko\", \"ven\")
    println(out)
}
";

fn lower_koven_source_for_debug(
    source_name: &str,
    source_text: &str,
) -> (UnitSource, Program, crate::ssa::model::FunctionId) {
    let unit = UnitSource::analyze(source_name, source_text).expect("frontend analysis");
    unit.assert_frontend_clean();
    let entry_decl = unit.declaration(
        "entry",
        lang_frontend::name_resolution::SymbolKind::Function,
    );
    let (program, entry_fn) = unit.lower_entry(entry_decl).expect("ssa lowering");
    (unit, program, entry_fn)
}

#[test]
fn dwarf_full_debug_emits_parameter_and_local_variables_deterministically() {
    let (unit, program, entry) = lower_koven_source_for_debug("vars.ko", VARS_SOURCE);
    let first =
        render_verified_program_with_debug(&program, unit.sources(), entry).expect("debug IR");
    let second =
        render_verified_program_with_debug(&program, unit.sources(), entry).expect("debug IR");
    crate::test_support::diagnostics::assert_text_eq!(first, second);

    assert!(first.contains("emissionKind: FullDebug"), "{first}");
    assert!(
        first.contains("!DILocalVariable(name: \"a\", arg: 1,"),
        "{first}"
    );
    assert!(
        first.contains("!DILocalVariable(name: \"flag\", arg: 2,"),
        "{first}"
    );
    assert!(first.contains("!DILocalVariable(name: \"sum\","), "{first}");
    assert!(
        first.contains("!DILocalVariable(name: \"ratio\","),
        "{first}"
    );
    assert!(
        first.contains("!DILocalVariable(name: \"current\","),
        "{first}"
    );
    assert!(
        first.contains("!DILocalVariable(name: \"result\","),
        "{first}"
    );
    assert_eq!(
        first.matches(", ptr %dbg.current,").count(),
        2,
        "mutable `var current` must emit two stores (initial + reassignment):\n{first}"
    );
    assert!(!first.contains("!DILocalVariable(name: \"_\""), "{first}");
    assert!(
        first.contains("DIBasicType(name: \"Int\", size: 32, encoding: DW_ATE_signed)"),
        "{first}"
    );
    assert!(
        first.contains("DIBasicType(name: \"Boolean\", size: 8, encoding: DW_ATE_boolean)"),
        "{first}"
    );
    assert!(
        first.contains("DIBasicType(name: \"Double\", size: 64, encoding: DW_ATE_float)"),
        "{first}"
    );

    let mut foreign = SourceMap::default();
    foreign
        .add_source("vars.ko", "fun entry() {}")
        .expect("foreign");
    let object = PathBuf::from(format!(
        "/tmp/koven-foreign-vars-debug-{}-{}.o",
        std::process::id(),
        NEXT_OBJECT.fetch_add(1, Ordering::Relaxed)
    ));
    assert!(matches!(
        emit_verified_object(&program, &foreign, entry, &object),
        Err(LlvmAdapterError::Debug(_))
    ));
    assert!(!object.exists());
}

#[test]
fn dwarf_full_debug_emits_string_struct_and_borrow_variables_deterministically() {
    let (unit, program, entry) = lower_koven_source_for_debug("str_vars.ko", STRING_VARS_SOURCE);
    let first =
        render_verified_program_with_debug(&program, unit.sources(), entry).expect("debug IR");
    let second =
        render_verified_program_with_debug(&program, unit.sources(), entry).expect("debug IR");
    crate::test_support::diagnostics::assert_text_eq!(first, second);

    assert_eq!(
        first
            .matches("!DICompositeType(tag: DW_TAG_structure_type, name: \"String\"")
            .count(),
        1,
        "expected a single shared DWARF String struct type:\n{first}"
    );
    assert!(
        first.contains("!DIDerivedType(tag: DW_TAG_member, name: \"bytes\""),
        "{first}"
    );
    assert!(
        first.contains("!DIDerivedType(tag: DW_TAG_member, name: \"length\""),
        "{first}"
    );
    assert!(
        first.contains("!DIDerivedType(tag: DW_TAG_member, name: \"capacity\""),
        "{first}"
    );
    assert!(
        first.contains("!DILocalVariable(name: \"borrowStr\", arg: 1,"),
        "{first}"
    );
    assert!(
        first.contains("!DILocalVariable(name: \"ownStr\", arg: 2,"),
        "{first}"
    );
    assert!(
        first.contains("!DILocalVariable(name: \"literal\","),
        "{first}"
    );
    assert!(
        first.contains("!DILocalVariable(name: \"dynamic\","),
        "{first}"
    );
    assert!(first.contains("!DILocalVariable(name: \"out\","), "{first}");
    assert!(
        first.contains("!DIExpression(DW_OP_deref)"),
        "borrowed String parameter must use DW_OP_deref location:\n{first}"
    );
    assert_eq!(
        first.matches(", ptr %dbg.dynamic,").count(),
        2,
        "mutable `var dynamic: String` must emit two stores (initial + reassignment):\n{first}"
    );
}

#[test]
#[cfg(target_os = "macos")]
fn macho_full_debug_dwarfdump_contains_parameters_and_locals() {
    let directory = TestDirectory::create();
    let source = directory.join("vars.ko");
    let source_name = source.to_str().expect("utf8 path");
    fs::write(&source, VARS_SOURCE).expect("write source");
    let (unit, program, entry) = lower_koven_source_for_debug(source_name, VARS_SOURCE);
    let object = directory.join("vars.o");
    let executable = directory.join("vars");
    emit_verified_object(&program, unit.sources(), entry, &object).expect("emit object");

    let dump = run(
        Command::new("/usr/bin/dwarfdump")
            .arg("--debug-info")
            .arg(&object),
        "dwarfdump --debug-info",
    );
    assert_success(&dump, "dwarfdump --debug-info");
    let dump_text = String::from_utf8_lossy(&dump.stdout);
    assert!(dump_text.contains("DW_TAG_formal_parameter"), "{dump_text}");
    assert!(dump_text.contains("DW_TAG_variable"), "{dump_text}");
    assert!(dump_text.contains("DW_AT_name\t(\"a\")"), "{dump_text}");
    assert!(dump_text.contains("DW_AT_name\t(\"flag\")"), "{dump_text}");
    assert!(dump_text.contains("DW_AT_name\t(\"sum\")"), "{dump_text}");
    assert!(dump_text.contains("DW_AT_name\t(\"ratio\")"), "{dump_text}");
    assert!(
        dump_text.contains("DW_AT_name\t(\"result\")"),
        "{dump_text}"
    );
    assert!(dump_text.contains("DW_AT_location"), "{dump_text}");

    let link = run(
        Command::new(crate::test_support::clang())
            .arg(&object)
            .arg("-o")
            .arg(&executable),
        "clang link",
    );
    assert_success(&link, "clang link");
    let output = run(&mut Command::new(&executable), "native executable");
    assert_success(&output, "native executable");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "42\n");
}

#[test]
#[cfg(target_os = "macos")]
fn macho_full_debug_dwarfdump_contains_string_struct_and_variables() {
    let directory = TestDirectory::create();
    let source = directory.join("str_vars.ko");
    let source_name = source.to_str().expect("utf8 path");
    fs::write(&source, STRING_VARS_SOURCE).expect("write source");
    let (unit, program, entry) = lower_koven_source_for_debug(source_name, STRING_VARS_SOURCE);
    let object = directory.join("str_vars.o");
    let executable = directory.join("str_vars");
    emit_verified_object(&program, unit.sources(), entry, &object).expect("emit object");

    let dump = run(
        Command::new("/usr/bin/dwarfdump")
            .arg("--debug-info")
            .arg(&object),
        "dwarfdump --debug-info",
    );
    assert_success(&dump, "dwarfdump --debug-info");
    let dump_text = String::from_utf8_lossy(&dump.stdout);
    assert!(dump_text.contains("DW_TAG_structure_type"), "{dump_text}");
    assert!(
        dump_text.contains("DW_AT_name\t(\"String\")"),
        "{dump_text}"
    );
    assert!(dump_text.contains("DW_AT_name\t(\"bytes\")"), "{dump_text}");
    assert!(
        dump_text.contains("DW_AT_name\t(\"length\")"),
        "{dump_text}"
    );
    assert!(
        dump_text.contains("DW_AT_name\t(\"capacity\")"),
        "{dump_text}"
    );
    assert!(
        dump_text.contains("DW_AT_name\t(\"borrowStr\")"),
        "{dump_text}"
    );
    assert!(
        dump_text.contains("DW_AT_name\t(\"ownStr\")"),
        "{dump_text}"
    );
    assert!(
        dump_text.contains("DW_AT_name\t(\"literal\")"),
        "{dump_text}"
    );
    assert!(
        dump_text.contains("DW_AT_name\t(\"dynamic\")"),
        "{dump_text}"
    );
    assert!(dump_text.contains("DW_AT_name\t(\"out\")"), "{dump_text}");

    let link = run(
        Command::new(crate::test_support::clang())
            .arg(&object)
            .arg("-o")
            .arg(&executable),
        "clang link",
    );
    assert_success(&link, "clang link");
    let output = run(&mut Command::new(&executable), "native executable");
    assert_success(&output, "native executable");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "hi!\nkoven\nkoven\n"
    );
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "requires debugserver task-port permission unavailable in ordinary sandbox or CI"]
fn lldb_reads_koven_parameter_and_local_variable_values() {
    let directory = TestDirectory::create();
    let source = directory.join("vars.ko");
    let source_name = source.to_str().expect("utf8 path");
    fs::write(&source, VARS_SOURCE).expect("write source");
    let (unit, program, entry) = lower_koven_source_for_debug(source_name, VARS_SOURCE);
    let object = directory.join("vars.o");
    let executable = directory.join("vars");
    emit_verified_object(&program, unit.sources(), entry, &object).expect("emit object");

    let link = run(
        Command::new(crate::test_support::clang())
            .arg(&object)
            .arg("-o")
            .arg(&executable),
        "clang link",
    );
    assert_success(&link, "clang link");

    let lldb = run(
        Command::new("/usr/bin/lldb")
            .arg("--batch")
            .arg("--file")
            .arg(&executable)
            .arg("-o")
            .arg("breakpoint set --file vars.ko --line 5")
            .arg("-o")
            .arg("breakpoint set --file vars.ko --line 7")
            .arg("-o")
            .arg("run")
            .arg("-o")
            .arg("frame variable")
            .arg("-o")
            .arg("continue")
            .arg("-o")
            .arg("frame variable"),
        "lldb frame variable",
    );
    assert_success(&lldb, "lldb frame variable");
    let stdout = String::from_utf8_lossy(&lldb.stdout);
    let (before_continue, after_continue) = stdout
        .split_once("(lldb) continue")
        .unwrap_or_else(|| panic!("expected two breakpoint stops:\n{stdout}"));
    assert!(
        before_continue.contains("stop reason = breakpoint 1."),
        "{before_continue}"
    );
    assert!(before_continue.contains("a = 32"), "{before_continue}");
    assert!(before_continue.contains("flag = true"), "{before_continue}");
    assert!(before_continue.contains("sum = 42"), "{before_continue}");
    assert!(before_continue.contains("ratio = 2.5"), "{before_continue}");
    assert!(
        before_continue.contains("current = 33"),
        "{before_continue}"
    );
    assert!(
        after_continue.contains("stop reason = breakpoint 2."),
        "{after_continue}"
    );
    assert!(after_continue.contains("current = 34"), "{after_continue}");
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "requires debugserver task-port permission unavailable in ordinary sandbox or CI"]
fn lldb_reads_koven_string_parameter_and_local_values() {
    let directory = TestDirectory::create();
    let source = directory.join("str_vars.ko");
    let source_name = source.to_str().expect("utf8 path");
    fs::write(&source, STRING_VARS_SOURCE).expect("write source");
    let (unit, program, entry) = lower_koven_source_for_debug(source_name, STRING_VARS_SOURCE);
    let object = directory.join("str_vars.o");
    let executable = directory.join("str_vars");
    emit_verified_object(&program, unit.sources(), entry, &object).expect("emit object");

    let link = run(
        Command::new(crate::test_support::clang())
            .arg(&object)
            .arg("-o")
            .arg(&executable),
        "clang link",
    );
    assert_success(&link, "clang link");

    let lldb = run(
        Command::new("/usr/bin/lldb")
            .arg("--batch")
            .arg("--file")
            .arg(&executable)
            .arg("-o")
            .arg("breakpoint set --file str_vars.ko --line 4")
            .arg("-o")
            .arg("breakpoint set --file str_vars.ko --line 6")
            .arg("-o")
            .arg("run")
            .arg("-o")
            .arg("frame variable")
            .arg("-o")
            .arg("memory read -c 3 dynamic.bytes")
            .arg("-o")
            .arg("continue")
            .arg("-o")
            .arg("frame variable")
            .arg("-o")
            .arg("memory read -c 5 dynamic.bytes"),
        "lldb string variables",
    );
    assert_success(&lldb, "lldb string variables");
    let stdout = String::from_utf8_lossy(&lldb.stdout);
    let (before_continue, after_continue) = stdout
        .split_once("(lldb) continue")
        .unwrap_or_else(|| panic!("expected two breakpoint stops:\n{stdout}"));
    assert!(
        before_continue.contains("stop reason = breakpoint 1."),
        "{before_continue}"
    );
    assert!(
        before_continue.contains("(String) borrowStr = (bytes ="),
        "{before_continue}"
    );
    assert!(
        before_continue.contains("length = 2, capacity = 0"),
        "{before_continue}"
    );
    assert!(
        before_continue.contains("(String) ownStr = (bytes ="),
        "{before_continue}"
    );
    assert!(
        before_continue.contains("length = 3, capacity = 0"),
        "{before_continue}"
    );
    assert!(
        before_continue.contains("length = 3, capacity = 3"),
        "{before_continue}"
    );
    assert!(before_continue.contains("hi!"), "{before_continue}");
    assert!(
        after_continue.contains("stop reason = breakpoint 2."),
        "{after_continue}"
    );
    assert!(
        after_continue.contains("length = 5, capacity = 5"),
        "{after_continue}"
    );
    assert!(after_continue.contains("koven"), "{after_continue}");
}

#[test]
fn compatibility_dwarf_emits_string_struct_and_reassignment_stores() {
    let source = "\
fun greet(prefix: String, own suffix: String): String {
    var msg = prefix + \"-\"
    for (tag in arrayOf(\"ok\")) {
        println(tag)
    }
    println(msg)
    msg = prefix + suffix
    return msg
}
fun entry() {
    println(greet(\"ko\", \"ven\"))
}
";
    let (unit, program, entry) = lower_koven_source_for_debug("compat_str.ko", source);
    let ir = render_verified_program_with_debug(&program, unit.sources(), entry).expect("debug IR");
    assert_eq!(
        ir.matches("!DICompositeType(tag: DW_TAG_structure_type, name: \"String\"")
            .count(),
        1,
        "{ir}"
    );
    assert!(
        ir.contains("!DILocalVariable(name: \"prefix\", arg: 1,"),
        "{ir}"
    );
    assert!(
        ir.contains("!DILocalVariable(name: \"suffix\", arg: 2,"),
        "{ir}"
    );
    assert!(ir.contains("!DILocalVariable(name: \"msg\","), "{ir}");
    assert!(ir.contains("!DIExpression(DW_OP_deref)"), "{ir}");
    assert_eq!(
        ir.matches(", ptr %dbg.msg,").count(),
        2,
        "Compatibility mutable `var msg: String` must emit two stores:\n{ir}"
    );
}
