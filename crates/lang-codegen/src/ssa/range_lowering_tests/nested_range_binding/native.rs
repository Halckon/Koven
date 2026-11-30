//! Observe identities and concrete contents at actual generated call boundaries.
use super::*;
use crate::native_tests::TestDirectory;
use std::{fs, process::Command};

#[test]
fn nested_shared_list_range_native_observes_exact_backing_until_consume() {
    let rooted = format!("package app\nimport koven.algorithms.take\n{CORE}");
    for (program, entry) in [memory_unit_with_entry(CORE), unit_with_entry(&rooted)] {
        let module = program.module(entry.module()).unwrap();
        let main = module.function(entry).unwrap();
        let forwarded = main
            .instructions
            .iter()
            .filter_map(|row| match row.operation {
                Operation::BorrowCall { callee, .. } => Some(callee),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [first, second] = forwarded.as_slice() else {
            panic!("actual ordered first and second dispatches");
        };
        let calls = main
            .instructions
            .iter()
            .filter_map(|row| match row.operation {
                Operation::DirectCall { callee, .. } => Some(callee),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [observe, consume] = calls.as_slice() else {
            panic!("actual observer followed by owning consumer");
        };
        let symbol = |id: FunctionId| {
            assert_eq!(id.module(), entry.module());
            let name = &module.function(id).unwrap().name;
            assert!(!name.contains(['"', '\\']));
            format!("f{}.{}", id.index(), name)
        };
        let stages = [*first, *second, *observe, *consume].map(|id| Some(symbol(id)));
        let ir = crate::llvm::render_verified_program(&program).unwrap();
        let observed = monitored(&ir, &stages, &symbol(entry));
        execute(
            &observed,
            include_str!("native_hooks.c"),
            b"slice: 7 (excluded: 9); one consume and release\n",
        );
    }
}

pub(in crate::ssa::range_lowering_tests) fn monitored(
    ir: &str,
    stages: &[Option<String>; 4],
    entry: &str,
) -> String {
    let symbols = stages
        .each_ref()
        .map(|s| s.as_ref().map(|s| [format!("@\"{s}\"("), format!("@{s}(")]));
    let mut stage = None;
    let mut observer_operand = None;
    let mut consume_entered = false;
    let mut returns = [0; 4];
    let mut out = String::new();
    for line in ir.lines() {
        if line.starts_with("define ") {
            stage = symbols
                .iter()
                .position(|names| names.iter().flatten().any(|name| line.contains(name)));
            if stage == Some(2) {
                let args = symbols[2]
                    .as_ref()
                    .unwrap()
                    .iter()
                    .find_map(|symbol| line.split_once(symbol))
                    .and_then(|(_, tail)| tail.split_once(')'))
                    .expect("actual observer definition")
                    .0;
                assert!(!args.contains(',') && args.starts_with("ptr "));
                observer_operand = args.split_whitespace().last();
                assert!(observer_operand.unwrap().starts_with('%'));
            }
        } else if line == "}" {
            stage = None;
            observer_operand = None;
        }
        let trimmed = line.trim();
        if stage == Some(3)
            && !consume_entered
            && trimmed
                .split_whitespace()
                .next()
                .is_some_and(|label| label.ends_with(':'))
        {
            // An owning consumer's actual entry is before its generated drops.
            out.push_str(line);
            out.push_str("\n  call void @test_range_consume_enter()\n");
            consume_entered = true;
            continue;
        }
        if let Some(stage) = stage {
            if stage < 2
                && let Some(ptr) = trimmed.strip_prefix("ret ptr ")
            {
                assert!(ptr.starts_with('%'));
                returns[stage] += 1;
                out.push_str(&format!(
                    "  call void @test_range_forward(i32 {stage}, ptr {ptr})\n"
                ));
            } else if stage == 2 && trimmed == "ret void" {
                let operand = observer_operand.unwrap();
                returns[stage] += 1;
                out.push_str(&format!(
                    "  call void @test_range_observer(ptr {operand})\n"
                ));
            } else if stage == 3 && trimmed == "ret void" {
                assert!(consume_entered);
                returns[stage] += 1;
                out.push_str("  call void @test_range_consume_return()\n");
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    assert_eq!(returns, stages.each_ref().map(|s| usize::from(s.is_some())));
    assert!(out.contains("@malloc(") && out.contains("@free("));
    let out = out
        .replace("@malloc(", "@test_range_alloc(")
        .replace("@free(", "@test_range_release(");
    format!(
        "{out}\ndeclare void @test_range_forward(i32, ptr)\ndeclare void @test_range_observer(ptr)\n\
         declare void @test_range_consume_enter()\ndeclare void @test_range_consume_return()\n\
         define void @test_drive() {{\nentry:\n  call void @\"{entry}\"()\n  ret void\n}}\n"
    )
}

pub(in crate::ssa::range_lowering_tests) fn execute(ir: &str, monitor: &str, stdout: &[u8]) {
    let dir = TestDirectory::create();
    let input = dir.join("nested-range.ll");
    let hooks = dir.join("hooks.c");
    let executable = dir.join("nested-range");
    fs::write(&input, ir).unwrap();
    fs::write(&hooks, monitor).unwrap();
    let linked = Command::new(crate::test_support::ir_clang())
        .arg(input)
        .arg(hooks)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(linked.status.success(), "{linked:?}");
    let output = Command::new(executable).output().unwrap();
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
    assert_eq!(output.stdout, stdout);
}
