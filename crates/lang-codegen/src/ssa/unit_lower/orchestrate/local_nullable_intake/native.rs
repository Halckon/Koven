//! Audit the real borrowed reader's buffer and exact backing release order.
use crate::ssa::model::{FunctionId, Program};

#[inline(never)]
pub(super) fn check(
    program: &Program,
    main: FunctionId,
    run: FunctionId,
    reader: FunctionId,
    rooted: bool,
) {
    use crate::native_tests::TestDirectory;
    use std::{fs, process::Command};

    let module = program.module(main.module()).unwrap();
    let symbol = |id: FunctionId| {
        assert_eq!(id.module(), main.module());
        let name = &module.function(id).unwrap().name;
        assert!(!name.contains(['"', '\\']));
        format!("f{}.{}", id.index(), name)
    };
    let (main, run, reader) = (symbol(main), symbol(run), symbol(reader));
    let spellings = |name: &str| [format!("@\"{name}\"("), format!("@{name}(")];
    let runs = spellings(&run);
    let readers = spellings(&reader);
    let ir = crate::llvm::render_verified_program(program).expect("ordinary verified LLVM");
    let mut ir_out = String::new();
    let (mut in_run, mut reader_arg, mut readers_found) = (false, None, 0);
    let (mut run_returns, mut reader_returns) = (0, 0);
    for line in ir.lines() {
        if line.starts_with("define ") {
            in_run = runs.iter().any(|name| line.contains(name));
            reader_arg = readers
                .iter()
                .find_map(|symbol| line.split_once(symbol))
                .map(|(_, suffix)| {
                    readers_found += 1;
                    let (args, _) = suffix.split_once(')').expect("LLVM reader signature");
                    assert!(!args.contains(',') && args.starts_with("ptr "));
                    let arg = args.split_whitespace().last().unwrap();
                    assert!(arg.starts_with('%'));
                    arg
                });
        }
        if line == "}" {
            in_run = false;
            reader_arg = None;
        }
        if line.trim() == "ret void" {
            if in_run {
                run_returns += 1;
                ir_out.push_str("  call void @test_run_return()\n");
            }
            if let Some(arg) = reader_arg {
                reader_returns += 1;
                // Sequential List header field zero is the runtime backing ptr.
                // Inspect the actual borrowed descriptor, not the equal payload alone.
                ir_out.push_str(&format!(
                    "  %nullable.test.backing = load ptr, ptr {arg}\n  call void @test_reader_return(ptr %nullable.test.backing)\n"
                ));
            }
        }
        ir_out.push_str(line);
        ir_out.push('\n');
    }
    assert_eq!((readers_found, run_returns, reader_returns), (1, 1, 1));
    assert!(ir_out.contains("@malloc(") && ir_out.contains("@free("));
    let ir_out = ir_out
        .replace("@malloc(", "@test_alloc(")
        .replace("@free(", "@test_release(");
    let ir_out = format!(
        "{ir_out}\ndeclare void @test_run_return()\ndeclare void @test_reader_return(ptr)\n\
         define void @test_drive() {{\nentry:\n  call void @\"{main}\"()\n  ret void\n}}\n"
    );
    let dir = TestDirectory::create();
    let input = dir.join("nullable.ll");
    let hooks = dir.join("lifetime.c");
    let executable = dir.join("nullable");
    fs::write(&input, ir_out).unwrap();
    fs::write(&hooks, include_str!("lifetime.c")).unwrap();
    let linked = Command::new(crate::test_support::clang())
        .arg(input)
        .arg(hooks)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(linked.status.success(), "rooted={rooted} {linked:?}");
    let output = Command::new(executable).output().unwrap();
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "rooted={rooted} {output:?}"
    );
    assert_eq!(
        output.stdout,
        b"zero returned\nread-old\ntwo returned\nreleases checked\n"
    );
}
