pub(super) const SOURCE: &str = r#"
fun observe(part: View<Int>): Unit {
    if (part.size == 1) { println("still live") }
}
fun consume(own xs: List<Int>): Unit {
    if (xs.size == 2) { println("owner") }
}
fun main(): Unit {
    val xs = listOf(7, 9)
    borrow val part = take(xs, 1)
    for (item in part) {
        if (item == 7) { println("element") }
    }
    observe(part)
    consume(xs)
}
"#;

#[test]
fn named_range_loop_reuse_native_keeps_backing_live_until_owner_consumer() {
    assert_native_backing_lifetime(SOURCE, "element\nstill live\nconsume entered\n", None);
}

#[test]
fn named_range_loop_reuse_native_zero_iterations_keeps_backing_live() {
    let source = SOURCE
        .replace("take(xs, 1)", "take(xs, 0)")
        .replace("part.size == 1", "part.size == 0");
    assert_native_backing_lifetime(&source, "still live\nconsume entered\n", None);
}

#[test]
fn named_range_loop_reuse_conditional_break_native_taken_or_exhausted() {
    for (first_and_second, takes_break) in [("7, 9", true), ("8, 9", false)] {
        let source = conditional_break_source().replace("7, 9", first_and_second);
        assert_native_backing_lifetime(
            &source,
            "still live\nconsume entered\n",
            Some(NativeLoopWatch {
                token: "break",
                transfers: usize::from(takes_break),
                elements: None,
            }),
        );
    }
}

#[test]
fn named_range_loop_reuse_conditional_continue_native_revisits_original_backing() {
    for (list, continues) in [("7, 9, 7", 2), ("8, 9, 10", 0)] {
        let source = conditional_break_source()
            .replace("break", "continue")
            .replace("7, 9", list)
            .replace("take(xs, 2)", "take(xs, 3)")
            .replace("size == 2", "size == 3");
        assert_native_backing_lifetime(
            &source,
            "still live\nconsume entered\n",
            Some(NativeLoopWatch {
                token: "continue",
                transfers: continues,
                elements: Some(3),
            }),
        );
    }
}

#[derive(Clone, Copy)]
struct NativeLoopWatch {
    token: &'static str,
    transfers: usize,
    elements: Option<usize>,
}

fn assert_native_backing_lifetime(source: &str, live_prefix: &str, watch: Option<NativeLoopWatch>) {
    use super::{memory_unit_with_entry, unit_with_entry};
    use crate::native_tests::{
        TestDirectory,
        boxed_enum_tests::{assert_success, write_counted_allocations},
    };
    use std::{fs::OpenOptions, io::Write, process::Command};

    // Leave the exact caller unchanged; the consumer announces entry while
    // the real read of xs.size is still ahead. Its final print may follow drop.
    let source = source.replace(
        "fun consume(own xs: List<Int>): Unit {",
        "fun consume(own xs: List<Int>): Unit { println(\"consume entered\")",
    );
    for rooted in [false, true] {
        let (program, entry) = if rooted {
            unit_with_entry(&format!(
                "package app\nimport koven.algorithms.take\n{source}"
            ))
        } else {
            memory_unit_with_entry(&source)
        };
        let mut llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if let Some(watch) = watch {
            let main = program
                .module(entry.module())
                .unwrap()
                .function(entry)
                .unwrap();
            add_native_transfer_observation(&mut llvm, main, &source, watch);
        }
        let directory = TestDirectory::create();
        let ir = directory.join("range-reuse.ll");
        let counter = directory.join("counter.c");
        let executable = directory.join("range-reuse");
        // The Ints and Range metadata are inline. The only physical allocation
        // is the original List backing, identity 0, live through consumer entry.
        assert!(llvm.contains("@write("));
        write_counted_allocations(
            &llvm.replace("@write(", "@counted_write("),
            1,
            Some(&[0]),
            &ir,
            &counter,
        );
        OpenOptions::new()
            .append(true)
            .open(&counter)
            .unwrap()
            .write_all(
                br#"
#include <unistd.h>
static size_t observable_bytes;
static int transfer_visits, element_visits;
void observe_native_transfer(void) {
    assert(allocations == 1 && releases == 0 && live[0]);
    ++transfer_visits;
}
void observe_native_element(void) {
    assert(allocations == 1 && releases == 0 && live[0]);
    ++element_visits;
}
__attribute__((destructor)) static void verify_loop_visits(void) {
    if (EXPECTED_TRANSFERS >= 0) assert(transfer_visits == EXPECTED_TRANSFERS);
    if (EXPECTED_ELEMENTS >= 0) assert(element_visits == EXPECTED_ELEMENTS);
}
ssize_t counted_write(int fd, const void *bytes, size_t size) {
    if (fd == STDOUT_FILENO && size) {
        if (observable_bytes < EXPECTED_LIVE_PREFIX) {
            assert(allocations == 1);
            assert(releases == 0);
            assert(live[0]);
        }
        observable_bytes += size;
    }
    return write(fd, bytes, size);
}
"#,
            )
            .unwrap();
        let linked = Command::new(crate::test_support::ir_clang())
            .arg(ir)
            .arg(counter)
            .arg(format!("-DEXPECTED_LIVE_PREFIX={}", live_prefix.len()))
            .arg(format!(
                "-DEXPECTED_TRANSFERS={}",
                watch.map_or(-1, |watch| watch.transfers as i32)
            ))
            .arg(format!(
                "-DEXPECTED_ELEMENTS={}",
                watch
                    .and_then(|watch| watch.elements)
                    .map_or(-1, |count| count as i32)
            ))
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(linked.status.success(), "{linked:?}");
        let run = Command::new(executable).output().unwrap();
        assert_success(&run, format!("{live_prefix}owner\n").as_bytes());
    }
}

fn conditional_break_source() -> String {
    SOURCE
        .replace("take(xs, 1)", "take(xs, 2)")
        .replace("part.size == 1", "part.size == 2")
        .replace(r#"println("element")"#, "break")
}

// Add an observation only on the emitted edge whose ordinary SSA terminator
// is anchored to the exact source transfer keyword, not the shared post-loop block.
fn add_native_transfer_observation(
    llvm: &mut String,
    function: &crate::ssa::model::Function,
    source: &str,
    watch: NativeLoopWatch,
) {
    use crate::ssa::model::{Operation, TerminatorKind};
    let expected_offset = source.find(watch.token).unwrap() - source.find("fun main").unwrap();
    let matching = function
        .blocks
        .iter()
        .filter(|block| {
            let Some(term) = &block.terminator else {
                return false;
            };
            let span = term.origin.span();
            matches!(term.kind, TerminatorKind::Branch(_))
                && span.end() - span.start() == watch.token.len()
                && span.start().checked_sub(function.origin.span().start()) == Some(expected_offset)
        })
        .collect::<Vec<_>>();
    let [transfer] = matching.as_slice() else {
        panic!("one exact source-anchored transfer branch");
    };
    add_native_loop_callback(
        llvm,
        function,
        transfer.id.index(),
        "observe_native_transfer",
    );
    if watch.elements.is_some() {
        let element_blocks = function
            .blocks
            .iter()
            .filter(|block| {
                block.instructions.iter().any(|id| {
                    matches!(
                        function.instructions[id.index()].operation,
                        Operation::RangeElementPlace { .. }
                    )
                })
            })
            .collect::<Vec<_>>();
        let [elements] = element_blocks.as_slice() else {
            panic!("one exact actual Range element block");
        };
        assert_ne!(transfer.id, elements.id);
        add_native_loop_callback(
            llvm,
            function,
            elements.id.index(),
            "observe_native_element",
        );
    }
}

fn add_native_loop_callback(
    llvm: &mut String,
    function: &crate::ssa::model::Function,
    block: usize,
    callback: &str,
) {
    let symbol = format!("f{}.{}", function.id.index(), function.name);
    let definition = llvm
        .lines()
        .find(|line| {
            line.starts_with("define ")
                && (line.contains(&format!("@{symbol}("))
                    || line.contains(&format!("@\"{symbol}\"(")))
        })
        .expect("real lowered entry function definition");
    let start = llvm.find(definition).unwrap();
    let end = start + llvm[start..].find("\n}").unwrap();
    let label = format!("\nbb{block}:");
    let selected = start
        + llvm[start..end]
            .find(&label)
            .expect("real native iteration block");
    let next_block = llvm[selected + 1..end]
        .find("\nbb")
        .map_or(end, |i| selected + 1 + i);
    let block_text = &llvm[selected..next_block];
    let statement = block_text.find("\n  br ").expect("real native branch");
    // Observe after transported LLVM phi values and the real edge cleanup.
    llvm.insert_str(
        selected + statement + 1,
        &format!("  call void @{callback}()\n"),
    );
    llvm.push_str(&format!("\ndeclare void @{callback}()\n"));
}

#[test]
fn named_range_loop_reuse_conditional_break_preserves_post_loop_owner() {
    assert_conditional_jump_ssa(&conditional_break_source(), false);
}

#[test]
fn named_range_loop_reuse_conditional_continue_preserves_post_loop_owner() {
    assert_conditional_jump_ssa(
        &conditional_break_source().replace("break", "continue"),
        true,
    );
}

fn assert_conditional_jump_ssa(source: &str, verify_continue_backedge: bool) {
    use super::{memory_unit_with_entry, unit_with_entry};
    use crate::ssa::{model::*, verify::verify_program};
    for rooted in [false, true] {
        let (program, entry) = if rooted {
            unit_with_entry(&format!(
                "package app\nimport koven.algorithms.take\n{source}"
            ))
        } else {
            memory_unit_with_entry(&source)
        };
        verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let caller = module.function(entry).unwrap();
        if verify_continue_backedge {
            let offset = source.find("continue").unwrap() - source.find("fun main").unwrap();
            let (site, edge) = caller
                .blocks
                .iter()
                .find_map(|block| {
                    let term = block.terminator.as_ref()?;
                    let span = term.origin.span();
                    let TerminatorKind::Branch(edge) = &term.kind else {
                        return None;
                    };
                    (span.end() - span.start() == "continue".len()
                        && span.start().checked_sub(caller.origin.span().start()) == Some(offset))
                    .then_some((block, edge))
                })
                .expect("actual continue branch");
            assert!(site.instructions.iter().any(|id| matches!(
                caller.instructions[id.index()].operation,
                Operation::BorrowEnd { .. }
            )));
            assert!(site.instructions.iter().all(|id| !matches!(
                caller.instructions[id.index()].operation,
                Operation::RangeEnd { .. } | Operation::Drop { .. }
            )));
            let mut pending = vec![edge.target];
            let mut seen = std::collections::HashSet::new();
            while let Some(id) = pending.pop() {
                if seen.insert(id) {
                    pending.extend(
                        caller.blocks[id.index()]
                            .terminator
                            .as_ref()
                            .unwrap()
                            .kind
                            .targets(),
                    );
                }
            }
            assert!(seen.contains(&site.id), "continue must be a real backedge");
        }
        let call = |suffix| {
            caller
                .instructions
                .iter()
                .find(|i| {
                    matches!(
                        &i.operation,
                        Operation::DirectCall { callee, .. }
                            if module.function(*callee).unwrap().name.contains(suffix)
                    )
                })
                .unwrap()
                .id
        };
        let observe = call("observe");
        let consume = call("consume");
        let ends: Vec<_> = caller
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::RangeEnd { .. }))
            .collect();
        let [range_end] = ends.as_slice() else {
            panic!("one shared post-loop RangeEnd")
        };
        let after = caller
            .blocks
            .iter()
            .find(|block| block.instructions.contains(&observe))
            .unwrap();
        let position = |id| {
            after
                .instructions
                .iter()
                .position(|&actual| actual == id)
                .unwrap()
        };
        assert!(position(observe) < position(range_end.id));
        assert!(position(range_end.id) < position(consume));
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}
