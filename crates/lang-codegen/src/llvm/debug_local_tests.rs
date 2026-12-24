use std::collections::BTreeMap;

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

fn parse_ir_metadata(ir: &str) -> BTreeMap<&str, &str> {
    ir.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if !trimmed.starts_with('!') {
                return None;
            }
            let (id, rest) = trimmed.split_once(" = ")?;
            Some((id, rest))
        })
        .collect()
}

fn extract_metadata_ref<'a>(node: &'a str, field: &str) -> Option<&'a str> {
    let needle = format!("{field}: ");
    let start = node.find(&needle)? + needle.len();
    let rest = &node[start..];
    let end = rest.find([',', ')', ' ']).unwrap_or(rest.len());
    Some(&rest[..end])
}

/// 按目标指针位宽校验 DWARF `String` 结构体布局、`bytes` 无 `baseType` 不透明指针，
/// 以及借用形参声明与 `DW_OP_deref` 的绑定关系。
fn assert_dwarf_string_layout_and_borrow_param(ir: &str, borrow_param: &str) {
    let ptr_bits = (std::mem::size_of::<usize>() as u64) * 8;
    let total_bits = ptr_bits * 3;
    let usize_name = if ptr_bits == 32 { "UInt" } else { "ULong" };
    let metadata = parse_ir_metadata(ir);

    let string_nodes: Vec<(&str, &str)> = metadata
        .iter()
        .filter(|(_, body)| {
            body.contains("!DICompositeType(tag: DW_TAG_structure_type, name: \"String\"")
        })
        .map(|(&id, &body)| (id, body))
        .collect();
    assert_eq!(
        string_nodes.len(),
        1,
        "expected a single shared DWARF String struct type:\n{ir}"
    );
    let (string_id, string_body) = string_nodes[0];
    assert!(
        string_body.contains(&format!("size: {total_bits}")),
        "String composite size must match 3 * pointer_bits ({total_bits}): {string_body}"
    );
    let elements_id = extract_metadata_ref(string_body, "elements")
        .unwrap_or_else(|| panic!("String composite missing elements: {string_body}"));
    let elements_body = metadata
        .get(elements_id)
        .unwrap_or_else(|| panic!("missing elements node {elements_id}"));
    let member_ids: Vec<&str> = elements_body
        .trim_start_matches("!{")
        .trim_end_matches('}')
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    assert_eq!(
        member_ids.len(),
        3,
        "String struct must have 3 members: {elements_body}"
    );

    let bytes_member = metadata[member_ids[0]];
    assert!(
        bytes_member.contains("!DIDerivedType(tag: DW_TAG_member, name: \"bytes\"")
            && bytes_member.contains(&format!("size: {ptr_bits}"))
            && !bytes_member.contains("offset:"),
        "String.bytes must be at offset 0 with size {ptr_bits}: {bytes_member}"
    );
    let bytes_ty_id = extract_metadata_ref(bytes_member, "baseType")
        .unwrap_or_else(|| panic!("String.bytes missing baseType: {bytes_member}"));
    let bytes_ty = metadata
        .get(bytes_ty_id)
        .unwrap_or_else(|| panic!("missing String.bytes type node {bytes_ty_id}"));
    assert!(
        bytes_ty.contains("!DIDerivedType(tag: DW_TAG_pointer_type,")
            && bytes_ty.contains(&format!("size: {ptr_bits}"))
            && extract_metadata_ref(bytes_ty, "baseType").is_none_or(|target| target == "null"),
        "String.bytes type must be an opaque pointer without non-null baseType: {bytes_ty}"
    );

    for (member_id, name, expected_offset) in [
        (member_ids[1], "length", ptr_bits),
        (member_ids[2], "capacity", ptr_bits * 2),
    ] {
        let member = metadata[member_id];
        assert!(
            member.contains(&format!(
                "!DIDerivedType(tag: DW_TAG_member, name: \"{name}\""
            )) && member.contains(&format!("size: {ptr_bits}"))
                && member.contains(&format!("offset: {expected_offset}")),
            "String.{name} must have size {ptr_bits} and offset {expected_offset}: {member}"
        );
        let base_id = extract_metadata_ref(member, "baseType")
            .unwrap_or_else(|| panic!("String.{name} missing baseType: {member}"));
        let base_ty = metadata
            .get(base_id)
            .unwrap_or_else(|| panic!("missing String.{name} type node {base_id}"));
        assert!(
            base_ty.contains(&format!(
                "!DIBasicType(name: \"{usize_name}\", size: {ptr_bits}, encoding: DW_ATE_unsigned)"
            )),
            "String.{name} must be unsigned target-width integer {usize_name}: {base_ty}"
        );
    }

    let borrow_var_id = metadata
        .iter()
        .find_map(|(&id, &body)| {
            (body.contains(&format!(
                "!DILocalVariable(name: \"{borrow_param}\", arg: 1,"
            )) && body.contains(&format!("type: {string_id}")))
            .then_some(id)
        })
        .unwrap_or_else(|| {
            panic!("missing DILocalVariable for `{borrow_param}` with type {string_id}:\n{ir}")
        });
    assert!(
        ir.contains(&format!(
            "#dbg_declare(ptr %dbg.{borrow_param}, {borrow_var_id}, !DIExpression(DW_OP_deref),"
        )),
        "expected #dbg_declare binding `%dbg.{borrow_param}` ({borrow_var_id}) to !DIExpression(DW_OP_deref):\n{ir}"
    );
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

    assert_dwarf_string_layout_and_borrow_param(&first, "borrowStr");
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

#[cfg(target_os = "macos")]
fn lldb_command_output<'a>(transcript: &'a str, command: &str) -> &'a str {
    let marker = format!("(lldb) {command}\n");
    let start = transcript
        .find(&marker)
        .unwrap_or_else(|| panic!("missing lldb command `{command}` in:\n{transcript}"))
        + marker.len();
    let rest = &transcript[start..];
    let end = rest.find("(lldb) ").unwrap_or(rest.len());
    &rest[..end]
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
            .arg("frame variable borrowStr")
            .arg("-o")
            .arg("memory read -c 2 borrowStr.bytes")
            .arg("-o")
            .arg("frame variable literal")
            .arg("-o")
            .arg("memory read -c 2 literal.bytes")
            .arg("-o")
            .arg("frame variable ownStr")
            .arg("-o")
            .arg("frame variable dynamic")
            .arg("-o")
            .arg("memory read -c 3 dynamic.bytes")
            .arg("-o")
            .arg("continue")
            .arg("-o")
            .arg("frame variable dynamic")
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

    let borrow_var = lldb_command_output(before_continue, "frame variable borrowStr");
    assert!(
        borrow_var.contains("(String) borrowStr = (bytes =")
            && borrow_var.contains("length = 2, capacity = 0"),
        "borrowStr fields mismatch:\n{borrow_var}"
    );
    let borrow_bytes = lldb_command_output(before_continue, "memory read -c 2 borrowStr.bytes");
    assert!(
        borrow_bytes.contains("ko") && !borrow_bytes.contains("hi"),
        "borrowStr.bytes must read `ko` (not `hi`):\n{borrow_bytes}"
    );

    let literal_var = lldb_command_output(before_continue, "frame variable literal");
    assert!(
        literal_var.contains("(String) literal = (bytes =")
            && literal_var.contains("length = 2, capacity = 0"),
        "literal fields mismatch:\n{literal_var}"
    );
    let literal_bytes = lldb_command_output(before_continue, "memory read -c 2 literal.bytes");
    assert!(
        literal_bytes.contains("hi") && !literal_bytes.contains("ko"),
        "literal.bytes control must read `hi`:\n{literal_bytes}"
    );

    let own_var = lldb_command_output(before_continue, "frame variable ownStr");
    assert!(
        own_var.contains("(String) ownStr = (bytes =")
            && own_var.contains("length = 3, capacity = 0"),
        "ownStr fields mismatch:\n{own_var}"
    );
    let dynamic_before = lldb_command_output(before_continue, "frame variable dynamic");
    assert!(
        dynamic_before.contains("(String) dynamic = (bytes =")
            && dynamic_before.contains("length = 3, capacity = 3"),
        "dynamic initial fields mismatch:\n{dynamic_before}"
    );
    let dynamic_before_bytes =
        lldb_command_output(before_continue, "memory read -c 3 dynamic.bytes");
    assert!(
        dynamic_before_bytes.contains("hi!"),
        "dynamic initial bytes must read `hi!`:\n{dynamic_before_bytes}"
    );

    assert!(
        after_continue.contains("stop reason = breakpoint 2."),
        "{after_continue}"
    );
    let dynamic_after = lldb_command_output(after_continue, "frame variable dynamic");
    assert!(
        dynamic_after.contains("(String) dynamic = (bytes =")
            && dynamic_after.contains("length = 5, capacity = 5"),
        "dynamic reassigned fields mismatch:\n{dynamic_after}"
    );
    let dynamic_after_bytes = lldb_command_output(after_continue, "memory read -c 5 dynamic.bytes");
    assert!(
        dynamic_after_bytes.contains("koven"),
        "dynamic reassigned bytes must read `koven`:\n{dynamic_after_bytes}"
    );
}

const GREET_DEBUG_SOURCE: &str = "\
fun greet(prefix: String, own suffix: String): String {
    var msg = prefix + \"-\"
    println(msg)
    msg = prefix + suffix
    return msg
}
fun entry() {
    println(greet(\"ko\", \"ven\"))
}
";
#[test]
fn compatibility_dwarf_emits_string_struct_and_reassignment_stores() {
    let unit = UnitSource::analyze("compat_str.ko", GREET_DEBUG_SOURCE).expect("frontend analysis");
    unit.assert_frontend_clean();
    let entry_decl = unit.declaration(
        "entry",
        lang_frontend::name_resolution::SymbolKind::Function,
    );
    // 显式强制走 Compatibility（per-family）路径并断言 greet 未被 Refine 接管，
    // 避免依赖正在迁移中的 Array<String> 循环碰巧回退。
    let ((program, entry), refined_routes) = crate::ssa::observe_routing(|| {
        crate::ssa::with_per_family_lowering(|| unit.lower_entry(entry_decl))
            .expect("compatibility ssa lowering")
    });
    let greet_fn = program.modules[0]
        .functions
        .iter()
        .find(|function| function.name.contains(".greet."))
        .expect("lowered greet function");
    assert!(
        !refined_routes.contains(&greet_fn.name),
        "greet must lower through Compatibility rather than Refine; refined={refined_routes:?}"
    );

    let ir = render_verified_program_with_debug(&program, unit.sources(), entry).expect("debug IR");
    assert_greet_debug_ir(&ir);
}

#[test]
fn default_refine_dwarf_emits_string_struct_and_reassignment_stores() {
    let unit = UnitSource::analyze("compat_str.ko", GREET_DEBUG_SOURCE).expect("frontend analysis");
    unit.assert_frontend_clean();
    let entry_decl = unit.declaration(
        "entry",
        lang_frontend::name_resolution::SymbolKind::Function,
    );
    let (result, refined_routes) = crate::ssa::observe_routing(|| unit.lower_entry(entry_decl));
    let (program, entry) = result.expect("ordinary Unit lowering");
    let greet_decl = unit.declaration(
        "greet",
        lang_frontend::name_resolution::SymbolKind::Function,
    );
    let greet_origin = crate::ssa::model::Origin::Source(unit.declaration_span(greet_decl));
    let [greet_fn] = program
        .modules
        .iter()
        .flat_map(|module| &module.functions)
        .filter(|function| function.origin == greet_origin)
        .collect::<Vec<_>>()[..]
    else {
        panic!("exactly one authored greet instance")
    };
    let ir = render_verified_program_with_debug(&program, unit.sources(), entry).expect("debug IR");
    assert_greet_debug_ir(&ir);
    assert!(
        refined_routes.contains(&greet_fn.name),
        "the original greet body must actually lower through Refine: {refined_routes:?}"
    );
}

fn assert_greet_debug_ir(ir: &str) {
    assert_dwarf_string_layout_and_borrow_param(ir, "prefix");
    assert!(
        ir.contains("!DILocalVariable(name: \"suffix\", arg: 2,"),
        "{ir}"
    );
    assert!(ir.contains("!DILocalVariable(name: \"msg\","), "{ir}");
    assert_eq!(
        ir.matches(", ptr %dbg.msg,").count(),
        2,
        "mutable `var msg: String` must emit two stores:\n{ir}"
    );
}
