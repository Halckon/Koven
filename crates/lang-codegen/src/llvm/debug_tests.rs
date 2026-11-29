use crate::test_support::diagnostics::assert_diagnostic;
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use lang_frontend::source::SourceMap;

use crate::ssa::model::{Operation, Origin, Program, ScalarConstant, SsaTypeKind, TerminatorKind};

use super::{
    LlvmAdapterError, debug::DebugPlan, emit_verified_object, render_verified_program_with_debug,
};

static NEXT_OBJECT: AtomicU64 = AtomicU64::new(0);
const NATIVE_SOURCE: &str = "fun helper(): Unit {\n}\nfun app(): Unit {\n    helper()\n}\n";

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn create() -> Self {
        let path = std::env::temp_dir().join(format!(
            "koven-dwarf-test-{}-{}",
            std::process::id(),
            NEXT_OBJECT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("test directory must be creatable");
        Self(path)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("owned test directory must be removable");
    }
}

fn debug_program() -> (SourceMap, Program, crate::ssa::model::FunctionId) {
    debug_program_with_file_names(false)
}

fn debug_program_with_file_names(
    physical: bool,
) -> (SourceMap, Program, crate::ssa::model::FunctionId) {
    let mut sources = SourceMap::default();
    let helper_source = sources
        .add_source_with_file_name(
            "z-helper.ko",
            "fun helper() {}\n",
            if physical {
                "/actual/z-helper.ko"
            } else {
                "z-helper.ko"
            },
        )
        .expect("helper source");
    let primary_text = "fun app() {\r\n    π\r\n}\r\n";
    let primary_source = sources
        .add_source_with_file_name(
            "primary.ko",
            primary_text,
            if physical {
                "/actual/primary.ko"
            } else {
                "primary.ko"
            },
        )
        .expect("primary source");
    let alpha_source = sources
        .add_source_with_file_name(
            "a-helper.ko",
            "fun alpha() {}\n",
            if physical {
                "/actual/a-helper.ko"
            } else {
                "a-helper.ko"
            },
        )
        .expect("alpha source");
    let helper_origin = Origin::Source(sources.span(helper_source, 0, 3).expect("helper span"));
    let function_origin =
        Origin::Source(sources.span(primary_source, 0, 3).expect("function span"));
    let pi_start = primary_text.find('π').expect("pi offset");
    let pi_span = sources
        .span(primary_source, pi_start, pi_start + 'π'.len_utf8())
        .expect("pi span");
    let return_start = primary_text.find('}').expect("return offset");
    let return_origin = Origin::Source(
        sources
            .span(primary_source, return_start, return_start + 1)
            .expect("return span"),
    );

    let mut program = Program::default();
    let module_id = program.add_module("debug");
    let module = program.module_mut(module_id).expect("module");
    let boolean = module.intern_type(SsaTypeKind::Boolean);

    let helper = module
        .add_function("helper", vec![], helper_origin.clone())
        .expect("helper function");
    let helper_block = module
        .function_mut(helper)
        .expect("helper function")
        .add_block(vec![], helper_origin.clone())
        .expect("helper block");
    module
        .function_mut(helper)
        .expect("helper function")
        .set_terminator(
            helper_block,
            TerminatorKind::Return { values: vec![] },
            helper_origin,
        )
        .expect("helper return");

    let alpha_origin = Origin::Source(sources.span(alpha_source, 0, 3).expect("alpha span"));
    let alpha = module
        .add_function("alpha", vec![], alpha_origin.clone())
        .expect("alpha function");
    let alpha_block = module
        .function_mut(alpha)
        .expect("alpha function")
        .add_block(vec![], alpha_origin.clone())
        .expect("alpha block");
    module
        .function_mut(alpha)
        .expect("alpha function")
        .set_terminator(
            alpha_block,
            TerminatorKind::Return { values: vec![] },
            alpha_origin,
        )
        .expect("alpha return");

    let fails = module
        .add_function(
            "fails",
            vec![],
            Origin::Source(sources.span(alpha_source, 4, 9).expect("fails span")),
        )
        .expect("fails function");
    let fails_origin = Origin::Synthetic {
        anchor: sources.span(alpha_source, 4, 9).expect("fails anchor"),
        reason: "runtime abort".to_owned(),
    };
    let fails_block = module
        .function_mut(fails)
        .expect("fails function")
        .add_block(vec![], fails_origin.clone())
        .expect("fails block");
    module
        .function_mut(fails)
        .expect("fails function")
        .set_terminator(fails_block, TerminatorKind::Abort, fails_origin)
        .expect("fails abort");

    let entry = module
        .add_function("app", vec![], function_origin.clone())
        .expect("app function");
    let entry_block = module
        .function_mut(entry)
        .expect("app function")
        .add_block(vec![], function_origin)
        .expect("app block");
    let function = module.function_mut(entry).expect("app function");
    function
        .append_instruction(
            entry_block,
            Operation::Constant(ScalarConstant::Boolean(true)),
            vec![crate::ssa::model::EntityType::Value(boolean)],
            Origin::Source(pi_span),
        )
        .expect("constant");
    function
        .append_instruction(
            entry_block,
            Operation::DirectCall {
                callee: helper,
                receiver: None,
                arguments: vec![],
            },
            vec![],
            Origin::Synthetic {
                anchor: pi_span,
                reason: "debug anchor".to_owned(),
            },
        )
        .expect("call");
    function
        .set_terminator(
            entry_block,
            TerminatorKind::Return { values: vec![] },
            return_origin,
        )
        .expect("return");
    (sources, program, entry)
}

fn native_debug_program(source_name: &str) -> (SourceMap, Program, crate::ssa::model::FunctionId) {
    let source_text = NATIVE_SOURCE;
    let mut sources = SourceMap::default();
    let source = sources
        .add_source(source_name, source_text)
        .expect("native debug source");
    let helper_start = source_text.find("fun helper").expect("helper offset");
    let helper_return = source_text[helper_start..]
        .find('}')
        .map(|offset| helper_start + offset)
        .expect("helper return offset");
    let app_start = source_text.find("fun app").expect("app offset");
    let call_start = source_text.rfind("helper()").expect("call offset");
    let app_return = source_text.rfind('}').expect("app return offset");
    let origin = |start: usize, len: usize| {
        Origin::Source(
            sources
                .span(source, start, start + len)
                .expect("native debug span"),
        )
    };

    let mut program = Program::default();
    let module_id = program.add_module("native-debug");
    let module = program.module_mut(module_id).expect("module");
    let helper = module
        .add_function("helper", vec![], origin(helper_start, 3))
        .expect("helper function");
    let helper_block = module
        .function_mut(helper)
        .expect("helper function")
        .add_block(vec![], origin(helper_start, 3))
        .expect("helper block");
    module
        .function_mut(helper)
        .expect("helper function")
        .set_terminator(
            helper_block,
            TerminatorKind::Return { values: vec![] },
            origin(helper_return, 1),
        )
        .expect("helper return");

    let entry = module
        .add_function("app", vec![], origin(app_start, 3))
        .expect("app function");
    let entry_block = module
        .function_mut(entry)
        .expect("app function")
        .add_block(vec![], origin(app_start, 3))
        .expect("app block");
    let function = module.function_mut(entry).expect("app function");
    function
        .append_instruction(
            entry_block,
            Operation::DirectCall {
                callee: helper,
                receiver: None,
                arguments: vec![],
            },
            vec![],
            origin(call_start, "helper()".len()),
        )
        .expect("helper call");
    function
        .set_terminator(
            entry_block,
            TerminatorKind::Return { values: vec![] },
            origin(app_return, 1),
        )
        .expect("app return");
    (sources, program, entry)
}

fn run(command: &mut Command, operation: &str) -> std::process::Output {
    command
        .output()
        .unwrap_or_else(|error| panic!("{operation} must launch: {error}"))
}

fn assert_success(output: &std::process::Output, operation: &str) {
    assert_diagnostic!(
        output.status.success(),
        "{operation} failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn debug_ir_maps_files_functions_unicode_and_synthetic_anchor_deterministically() {
    let (sources, program, entry) = debug_program();
    let plan = DebugPlan::build(&sources, &program.modules[0], entry).expect("debug plan");
    assert_eq!(
        plan.ordered_source_names(),
        ["a-helper.ko", "primary.ko", "z-helper.ko"]
    );
    let first = render_verified_program_with_debug(&program, &sources, entry).expect("debug IR");
    let second = render_verified_program_with_debug(&program, &sources, entry).expect("debug IR");

    crate::test_support::diagnostics::assert_text_eq!(first, second);
    assert_eq!(first.matches("!DICompileUnit(").count(), 1);
    assert!(first.contains("language: DW_LANG_C"));
    assert!(first.contains("producer: \"kovenc\""));
    assert!(first.contains("emissionKind: LineTablesOnly"));
    assert!(first.contains("filename: \"primary.ko\", directory: \"\""));
    assert!(first.contains("filename: \"a-helper.ko\", directory: \"\""));
    assert!(first.contains("filename: \"z-helper.ko\", directory: \"\""));
    assert_eq!(first.matches("!DISubprogram(").count(), 4);
    assert!(first.contains("name: \"app\", linkageName: \"f3.app\""));
    assert!(first.contains("name: \"helper\", linkageName: \"f0.helper\""));
    assert!(first.contains("name: \"alpha\", linkageName: \"f1.alpha\""));
    assert!(first.contains("name: \"fails\", linkageName: \"f2.fails\""));
    assert!(first.contains("declare void @abort()"));
    assert!(!first.contains("!DISubprogram(name: \"abort\""));
    assert!(first.contains("line: 2, column: 5"));
    assert!(first.contains("line: 3, column: 1"));
    assert!(!first.contains("name: \"main\""));
}

#[test]
fn foreign_source_map_fails_before_debug_object_is_written() {
    let (_sources, program, entry) = debug_program();
    let mut foreign = SourceMap::default();
    foreign
        .add_source("primary.ko", "fun app() {}")
        .expect("foreign source");
    let object = PathBuf::from(format!(
        "/tmp/koven-foreign-debug-{}-{}.o",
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
#[cfg(target_os = "macos")]
fn macho_line_table_resolves_a_koven_source_breakpoint_in_lldb() {
    let directory = TestDirectory::create();
    let source = directory.join("debug.ko");
    let source_name = source.to_str().expect("temporary path must be UTF-8");
    let (sources, program, entry) = native_debug_program(source_name);
    fs::write(&source, NATIVE_SOURCE).expect("source snapshot write");
    let object = directory.join("debug.o");
    let executable = directory.join("debug");
    emit_verified_object(&program, &sources, entry, &object).expect("debug object");

    let dwarf = run(
        Command::new("/usr/bin/dwarfdump")
            .arg("--debug-line")
            .arg(&object),
        "dwarfdump",
    );
    assert_success(&dwarf, "dwarfdump");
    let dwarf_text = String::from_utf8_lossy(&dwarf.stdout);
    assert!(
        dwarf_text.contains(source.parent().unwrap().to_str().unwrap()),
        "{dwarf_text}"
    );
    assert!(dwarf_text.contains("name: \"debug.ko\""), "{dwarf_text}");
    assert!(
        dwarf_text.lines().any(|line| {
            let fields = line.split_whitespace().collect::<Vec<_>>();
            fields.get(1) == Some(&"4") && fields.get(2) == Some(&"5")
        }),
        "{dwarf_text}"
    );

    let link = run(
        Command::new(crate::test_support::clang())
            .arg(&object)
            .arg("-o")
            .arg(&executable),
        "clang link",
    );
    assert_success(&link, "clang link");
    let normal = run(&mut Command::new(&executable), "native executable");
    assert_eq!(normal.status.code(), Some(0));

    let lldb = run(
        Command::new("/usr/bin/lldb")
            .arg("--batch")
            .arg("--file")
            .arg(&executable)
            .arg("-o")
            .arg("breakpoint set --file debug.ko --line 4")
            .arg("-o")
            .arg("breakpoint list 1")
            .arg("-o")
            .arg("image lookup -n app"),
        "lldb",
    );
    assert_success(&lldb, "lldb");
    let lldb_text = format!(
        "{}{}",
        String::from_utf8_lossy(&lldb.stdout),
        String::from_utf8_lossy(&lldb.stderr)
    );
    assert!(lldb_text.contains("locations = 1"), "{lldb_text}");
    assert!(lldb_text.contains("app + 4 at debug.ko:4:5"), "{lldb_text}");
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "requires debugserver task-port permission unavailable in ordinary sandbox or CI"]
fn lldb_hits_a_koven_source_breakpoint_and_reports_the_frame() {
    let directory = TestDirectory::create();
    let source = directory.join("debug.ko");
    let source_name = source.to_str().expect("temporary path must be UTF-8");
    let (sources, program, entry) = native_debug_program(source_name);
    fs::write(&source, NATIVE_SOURCE).expect("source snapshot write");
    let object = directory.join("debug.o");
    let executable = directory.join("debug");
    emit_verified_object(&program, &sources, entry, &object).expect("debug object");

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
            .arg("breakpoint set --file debug.ko --line 4")
            .arg("-o")
            .arg("run")
            .arg("-o")
            .arg("thread backtrace"),
        "lldb breakpoint hit",
    );
    assert_success(&lldb, "lldb breakpoint hit");
    let lldb_text = format!(
        "{}{}",
        String::from_utf8_lossy(&lldb.stdout),
        String::from_utf8_lossy(&lldb.stderr)
    );
    assert!(lldb_text.contains("Breakpoint 1: where ="), "{lldb_text}");
    assert!(
        lldb_text.contains("stop reason = breakpoint 1."),
        "{lldb_text}"
    );
    assert!(lldb_text.contains("frame #0:"), "{lldb_text}");
    assert!(lldb_text.contains("app at debug.ko:4:5"), "{lldb_text}");
}

#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
fn elf_line_table_records_koven_source_locations_and_runs() {
    let directory = TestDirectory::create();
    let source = directory.join("debug.ko");
    let (sources, program, entry) = native_debug_program(source.to_str().unwrap());
    fs::write(&source, NATIVE_SOURCE).expect("source snapshot write");
    let object = directory.join("debug.o");
    let executable = directory.join("debug");
    emit_verified_object(&program, &sources, entry, &object).expect("debug ELF object");
    crate::test_support::assert_native_object(&fs::read(&object).unwrap());

    let tool = std::env::var_os("LLVM_SYS_211_PREFIX")
        .map(PathBuf::from)
        .map(|prefix| prefix.join("bin/llvm-dwarfdump"))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("llvm-dwarfdump"));
    let dwarf = run(
        Command::new(tool).arg("--debug-line").arg(&object),
        "llvm-dwarfdump",
    );
    assert_success(&dwarf, "llvm-dwarfdump");
    let text = String::from_utf8_lossy(&dwarf.stdout);
    assert!(text.contains("debug.ko"), "{text}");
    assert!(
        text.lines().any(|line| {
            let fields = line.split_whitespace().collect::<Vec<_>>();
            fields.get(1) == Some(&"4") && fields.get(2) == Some(&"5")
        }),
        "{text}"
    );

    let link = run(
        Command::new("/usr/bin/cc")
            .arg(&object)
            .arg("-o")
            .arg(&executable),
        "cc link",
    );
    assert_success(&link, "cc link");
    let executed = run(&mut Command::new(&executable), "native ELF executable");
    assert_eq!(executed.status.code(), Some(0));
}

#[test]
fn physical_debug_files_keep_logical_order_and_abort_location() {
    let (sources, program, entry) = debug_program_with_file_names(true);
    let plan = DebugPlan::build(&sources, &program.modules[0], entry).expect("debug plan");
    assert_eq!(
        plan.ordered_source_names(),
        ["a-helper.ko", "primary.ko", "z-helper.ko"]
    );
    let first = render_verified_program_with_debug(&program, &sources, entry).expect("debug IR");
    assert_eq!(
        first,
        render_verified_program_with_debug(&program, &sources, entry).expect("repeat IR")
    );
    for name in ["primary.ko", "a-helper.ko", "z-helper.ko"] {
        assert!(
            first.contains(&format!("filename: \"/actual/{name}\"")),
            "{first}"
        );
    }
    let context = inkwell::context::Context::create();
    let llvm = context.create_module("location");
    let emitter = super::debug::DebugEmitter::new(&context, &llvm, plan, 8);
    let function = program.modules[0].function(entry).expect("entry");
    assert_eq!(
        emitter.abort_location(&function.origin).expect("location"),
        "  at primary.ko:1:1\n"
    );
}

pub(crate) mod string_tests {
    use crate::test_support::diagnostics::assert_diagnostic;
    use lang_frontend::source::SourceMap;

    use crate::ssa::model::{
        EntityId, EntityType, LoanKind, Operation, Origin, Program, SsaTypeId, TerminatorKind,
        ValueId,
    };

    use super::super::render_verified_program;

    fn origin() -> Origin {
        let mut sources = SourceMap::default();
        let source = sources
            .add_source("string-runtime.ko", "fun main(): Bool")
            .expect("source");
        Origin::Source(sources.span(source, 0, 3).expect("span"))
    }

    fn value(entity: EntityId) -> ValueId {
        let EntityId::Value(value) = entity else {
            panic!("expected value")
        };
        value
    }

    fn literal(
        function: &mut crate::ssa::model::Function,
        block: crate::ssa::model::BlockId,
        string: SsaTypeId,
        bytes: &[u8],
        origin: &Origin,
    ) -> ValueId {
        value(
            function
                .append_instruction(
                    block,
                    Operation::StringLiteral {
                        string,
                        bytes: bytes.to_vec(),
                    },
                    vec![EntityType::Value(string)],
                    origin.clone(),
                )
                .expect("literal")
                .1[0],
        )
    }

    #[test]
    fn string_runtime_ir_has_target_layout_checked_concat_equality_print_and_drop() {
        let origin = origin();
        let mut program = Program::default();
        let module_id = program.add_module("string_runtime");
        let module = program.module_mut(module_id).expect("module");
        let string = module.add_string_owner_type();
        let boolean = module.intern_type(crate::ssa::model::SsaTypeKind::Boolean);
        let function_id = module
            .add_function("exercise", vec![boolean], origin.clone())
            .expect("function");
        let function = module.function_mut(function_id).expect("function");
        let entry = function
            .add_block(Vec::new(), origin.clone())
            .expect("entry");
        let left = literal(function, entry, string, b"A\0", &origin);
        let right = literal(function, entry, string, "界".as_bytes(), &origin);
        let joined = value(
            function
                .append_instruction(
                    entry,
                    Operation::StringConcat {
                        left: EntityId::Value(left),
                        right: EntityId::Value(right),
                    },
                    vec![EntityType::Value(string)],
                    origin.clone(),
                )
                .expect("concat")
                .1[0],
        );
        let equal = value(
            function
                .append_instruction(
                    entry,
                    Operation::StringEqual {
                        left: EntityId::Value(joined),
                        right: EntityId::Value(left),
                    },
                    vec![EntityType::Value(boolean)],
                    origin.clone(),
                )
                .expect("equal")
                .1[0],
        );
        let place = function
            .append_instruction(
                entry,
                Operation::RootPlace { owner: joined },
                vec![EntityType::Place(string)],
                origin.clone(),
            )
            .expect("root place")
            .1[0];
        let EntityId::Place(place) = place else {
            panic!("expected place")
        };
        let loan = function
            .append_instruction(
                entry,
                Operation::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                },
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: string,
                }],
                origin.clone(),
            )
            .expect("loan")
            .1[0];
        let EntityId::Loan(loan) = loan else {
            panic!("expected loan")
        };
        function
            .append_instruction(
                entry,
                Operation::PrintString { value: loan },
                Vec::new(),
                origin.clone(),
            )
            .expect("print");
        function
            .append_instruction(
                entry,
                Operation::BorrowEnd { loan },
                Vec::new(),
                origin.clone(),
            )
            .expect("borrow end");
        for owner in [joined, right, left] {
            function
                .append_instruction(entry, Operation::Drop { owner }, Vec::new(), origin.clone())
                .expect("drop");
        }
        function
            .set_terminator(
                entry,
                TerminatorKind::Return {
                    values: vec![equal],
                },
                origin,
            )
            .expect("return");

        let ir = render_verified_program(&program).expect("String program must lower and verify");
        assert!(ir.contains("type { ptr, i64, i64 }"));
        assert!(ir.contains("private constant [2 x i8] c\"A\\00\""));
        assert!(ir.contains("call ptr @malloc(i64"));
        assert!(ir.contains("call void @llvm.memcpy"));
        assert!(ir.contains("icmp ult i64"));
        assert!(ir.contains("load i8, ptr"));
        assert_eq!(ir.matches("call i64 @write(i32 1, ptr").count(), 2);
        assert!(ir.contains("extractvalue %koven.string"));
        assert!(ir.contains("call void @free(ptr"));
    }

    #[test]
    fn empty_static_string_uses_sentinel_cap_zero_without_allocation() {
        let origin = origin();
        let mut program = Program::default();
        let module_id = program.add_module("empty_string");
        let module = program.module_mut(module_id).expect("module");
        let string = module.add_string_owner_type();
        let function_id = module
            .add_function("empty", Vec::new(), origin.clone())
            .expect("function");
        let function = module.function_mut(function_id).expect("function");
        let entry = function
            .add_block(Vec::new(), origin.clone())
            .expect("entry");
        let empty = literal(function, entry, string, b"", &origin);
        function
            .append_instruction(
                entry,
                Operation::Drop { owner: empty },
                Vec::new(),
                origin.clone(),
            )
            .expect("drop");
        function
            .set_terminator(entry, TerminatorKind::Return { values: Vec::new() }, origin)
            .expect("return");

        let ir = render_verified_program(&program).expect("empty String must lower and verify");
        // ADR-0033: the empty literal points at the shared non-null sentinel, capacity 0.
        assert_diagnostic!(
            ir.contains("@koven.zst.sentinel = private constant i8 0"),
            "{ir}"
        );
        assert_diagnostic!(!ir.contains("%koven.string.t0 zeroinitializer"), "{ir}");
        assert_diagnostic!(!ir.contains("ptr null"), "{ir}");
        assert!(!ir.contains("declare ptr @malloc"));
        assert!(!ir.contains("llvm.memcpy"));
    }
}

mod local_variables {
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
}
