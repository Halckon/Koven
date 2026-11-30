//! Native observation of the original owner's early-return and delivery lanes.
use super::CORE;
use crate::{
    native_tests::{TestDirectory, boxed_enum_tests::unit_source::UnitSource},
    ssa::model::{Function, FunctionId, Operation},
};
use lang_frontend::name_resolution::SymbolKind;
use std::{fs, process::Command};

#[test]
fn ordinary_pending_owned_native_releases_exact_backing_on_all_four_paths() {
    // The original three declarations, including the empty reader, are byte exact.
    // Read the real borrowed descriptor at the generated reader, not a changed source.
    let source = format!(
        "{CORE}\nfun main() {{
            run(listOf(11), listOf(22, 23), true, true)
            run(listOf(11), listOf(22, 23), false, true)
            run(listOf(11), listOf(22, 23), true, false)
            run(listOf(11), listOf(22, 23), false, false)
        }}"
    );
    for rooted in [false, true] {
        let checked = if rooted {
            UnitSource::analyze_rooted("pending-owned-native.ko", &source)
        } else {
            UnitSource::analyze("pending-owned-native.ko", &source)
        }
        .unwrap();
        let (program, main) = checked
            .lower_entry(checked.declaration("main", SymbolKind::Function))
            .unwrap_or_else(|err| panic!("ordinary rooted={rooted}: {err:?}"));
        let module = program.module(main.module()).unwrap();
        let function = |id| module.function(id).unwrap();
        let [run, second, third, fourth]: [FunctionId; 4] =
            direct_calls(function(main)).try_into().unwrap();
        assert_eq!([second, third, fourth], [run; 3]);
        let invoke: [FunctionId; 2] = direct_calls(function(run)).try_into().unwrap();
        assert_ne!(invoke[0], invoke[1]);
        let thunks = function(run)
            .instructions
            .iter()
            .filter_map(|row| match row.operation {
                Operation::ClosureConstruct { thunk, .. } => Some(thunk),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [left, right] = thunks.as_slice() else {
            panic!("two actual owned closure thunks");
        };
        assert_ne!(left, right);
        let readers = direct_calls(function(*left));
        let [reader] = readers.as_slice() else {
            panic!("exact original Reader called by both thunks");
        };
        assert_eq!(direct_calls(function(*right)), readers);

        let symbol = |id: FunctionId| {
            assert_eq!(id.module(), main.module());
            let name = &function(id).name;
            assert!(!name.contains(['"', '\\']));
            format!("f{}.{}", id.index(), name)
        };
        let ir = crate::llvm::render_verified_program(&program).unwrap();
        let invoke = invoke.map(symbol);
        let monitored = monitor(&ir, &symbol(run), &invoke, &symbol(*reader), &symbol(main));
        check_executable(&monitored, rooted);
    }
}

fn direct_calls(function: &Function) -> Vec<FunctionId> {
    function
        .instructions
        .iter()
        .filter_map(|row| match row.operation {
            Operation::DirectCall { callee, .. } => Some(callee),
            _ => None,
        })
        .collect()
}

fn monitor(ir: &str, run: &str, invoke: &[String; 2], reader: &str, main: &str) -> String {
    let spelling = |name: &str| [format!("@\"{name}\"("), format!("@{name}(")];
    let run = spelling(run);
    let invoke = invoke.each_ref().map(|sym| spelling(sym));
    let reader = spelling(reader);
    let mut out = String::new();
    let (mut in_run, mut in_invoke, mut reader_arg) = (false, false, None);
    let (mut run_returns, mut invoke_returns, mut reader_returns) = (0, 0, 0);
    for line in ir.lines() {
        if line.starts_with("define ") {
            in_run = run.iter().any(|name| line.contains(name));
            in_invoke = invoke.iter().flatten().any(|name| line.contains(name));
            reader_arg = reader
                .iter()
                .find_map(|name| line.split_once(name))
                .map(|(_, tail)| {
                    let (args, _) = tail.split_once(')').expect("reader signature");
                    assert!(!args.contains(',') && args.starts_with("ptr "));
                    let arg = args.split_whitespace().last().unwrap();
                    assert!(arg.starts_with('%'));
                    arg
                });
        } else if line == "}" {
            (in_run, in_invoke, reader_arg) = (false, false, None);
        }
        if line.trim() == "ret void" {
            if in_run {
                run_returns += 1;
                out.push_str("  call void @test_run_return()\n");
            }
            if in_invoke {
                invoke_returns += 1;
                out.push_str("  call void @test_invoke_return()\n");
            }
            if let Some(arg) = reader_arg {
                reader_returns += 1;
                out.push_str(&format!(
                    "  %pending.test.backing = load ptr, ptr {arg}\n  call void @test_reader(ptr %pending.test.backing)\n"
                ));
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    assert!(run_returns > 0);
    assert_eq!((invoke_returns, reader_returns), (2, 1));
    assert!(out.contains("@malloc(") && out.contains("@free("));
    let out = out
        .replace("@malloc(", "@test_alloc(")
        .replace("@free(", "@test_release(");
    format!(
        "{out}\ndeclare void @test_run_return()\ndeclare void @test_invoke_return()\n\
         declare void @test_reader(ptr)\ndefine void @test_drive() {{\nentry:\n  call void @\"{main}\"()\n  ret void\n}}\n"
    )
}

fn check_executable(ir: &str, rooted: bool) {
    let dir = TestDirectory::create();
    let input = dir.join("pending-owned.ll");
    let hooks = dir.join("lifetime.c");
    let executable = dir.join("pending-owned");
    fs::write(&input, ir).unwrap();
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
    assert_eq!(output.stdout, b"four owned paths checked\n");
}
