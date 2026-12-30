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

#[test]
fn named_range_loop_return_native_distinguishes_early_drop_from_normal_transfer() {
    assert_return_cleanup_native(&conditional_return_source());
}

#[test]
fn named_range_loop_block_return_native_preserves_physical_release() {
    assert_return_cleanup_native(&conditional_block_return_source());
}

fn assert_return_cleanup_native(source: &str) {
    for (list, returns) in [("7, 9", true), ("8, 9", false)] {
        let source = source.replace("7, 9", list);
        assert_native_backing_lifetime(
            &source,
            if returns {
                ""
            } else {
                "still live\nconsume entered\n"
            },
            Some(NativeLoopWatch {
                token: "return",
                transfers: usize::from(returns),
                elements: Some(if returns { 1 } else { 2 }),
            }),
        );
    }
}

#[test]
fn named_range_loop_print_return_native_observes_live_list_at_stdout() {
    let source = conditional_print_return_source().replace(
        "fun main(): Unit { scan() }",
        r#"fun main(): Unit { scan(); println("returned") }"#,
    );
    for (list, live_prefix, expected) in [
        ("7, 9", "logged\n", "logged\nreturned\n"),
        (
            "8, 9",
            "still live\nconsume entered\n",
            "still live\nconsume entered\nowner\nreturned\n",
        ),
    ] {
        assert_native_backing_lifetime_with_stdout(
            &source.replace("7, 9", list),
            live_prefix,
            expected,
            None,
            true,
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
    let owner = if watch.is_some_and(|watch| watch.token == "return" && watch.transfers == 1) {
        ""
    } else {
        "owner\n"
    };
    assert_native_backing_lifetime_with_stdout(
        source,
        live_prefix,
        &format!("{live_prefix}{owner}"),
        watch,
        false,
    );
}

fn assert_native_backing_lifetime_with_stdout(
    source: &str,
    live_prefix: &str,
    expected_stdout: &str,
    watch: Option<NativeLoopWatch>,
    caller_marker: bool,
) {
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
            let module = program.module(entry.module()).unwrap();
            let function = if watch.token == "return" {
                module
                    .functions
                    .iter()
                    .find(|f| f.name.contains("scan"))
                    .unwrap()
            } else {
                module.function(entry).unwrap()
            };
            add_native_transfer_observation(&mut llvm, function, &source, watch);
        }
        let directory = TestDirectory::create();
        let ir = directory.join("range-reuse.ll");
        let counter = directory.join("counter.c");
        let executable = directory.join("range-reuse");
        // The Ints and Range metadata are inline. The only physical allocation
        // is the original List backing, identity 0, live through consumer entry.
        assert!(llvm.contains("@write("));
        write_counted_allocations(
            &crate::test_support::hook_writes(&llvm, "counted_write"),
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
#include <string.h>
static size_t observable_bytes;
static int caller_markers;
static int transfer_visits, element_visits;
void observe_native_transfer(void) {
    assert(allocations == 1);
    if (TRANSFER_IS_RETURN) assert(releases == 1 && !live[0]);
    else assert(releases == 0 && live[0]);
    ++transfer_visits;
}
void observe_native_element(void) {
    assert(allocations == 1 && releases == 0 && live[0]);
    ++element_visits;
}
__attribute__((destructor)) static void verify_loop_visits(void) {
    if (EXPECTED_TRANSFERS >= 0) assert(transfer_visits == EXPECTED_TRANSFERS);
    if (EXPECTED_ELEMENTS >= 0) assert(element_visits == EXPECTED_ELEMENTS);
    if (EXPECT_CALLER_MARKER) assert(caller_markers == 1);
}
ssize_t counted_write(int fd, const void *bytes, size_t size) {
    if (fd == STDOUT_FILENO && size) {
        if (observable_bytes < EXPECTED_LIVE_PREFIX) {
            assert(allocations == 1);
            assert(releases == 0);
            assert(live[0]);
        }
        /* A real write in the caller after scan() has returned. */
        if (EXPECT_CALLER_MARKER && size == sizeof("returned") - 1
                && !memcmp(bytes, "returned", size)) {
            assert(allocations == 1 && releases == 1 && !live[0]);
            ++caller_markers;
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
            .arg(format!(
                "-DTRANSFER_IS_RETURN={}",
                u8::from(watch.is_some_and(|w| w.token == "return"))
            ))
            .arg(format!(
                "-DEXPECT_CALLER_MARKER={}",
                u8::from(caller_marker)
            ))
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(linked.status.success(), "{linked:?}");
        let run = Command::new(executable).output().unwrap();
        assert_success(&run, expected_stdout.as_bytes());
    }
}

fn conditional_break_source() -> String {
    SOURCE
        .replace("take(xs, 1)", "take(xs, 2)")
        .replace("part.size == 1", "part.size == 2")
        .replace(r#"println("element")"#, "break")
}

fn conditional_return_source() -> String {
    conditional_break_source()
        .replace("break", "return")
        .replace("fun main(): Unit {", "fun scan(): Unit {")
        + "\nfun main(): Unit { scan() }\n"
}

fn conditional_block_return_source() -> String {
    conditional_return_source().replace("{ return }", "{ block { return } }")
}

fn conditional_print_return_source() -> String {
    conditional_return_source().replace("{ return }", r#"{ println("logged"); return }"#)
}

// Add an observation only on the emitted edge whose ordinary SSA terminator
// is anchored to the exact source transfer keyword, not the shared post-loop block.
mod native_observers;
use native_observers::add_native_transfer_observation;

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
            memory_unit_with_entry(source)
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

#[test]
fn named_range_loop_return_retires_provider_and_owner_only_on_early_ssa() {
    assert_return_cleanup_ssa(&conditional_return_source());
}

#[test]
fn named_range_loop_block_return_preserves_exact_ssa() {
    assert_return_cleanup_ssa(&conditional_block_return_source());
}

#[test]
fn named_range_loop_print_return_preserves_exact_ssa() {
    assert_return_cleanup_ssa(&conditional_print_return_source());
}

fn assert_return_cleanup_ssa(source: &str) {
    use super::{memory_unit_with_entry, unit_with_entry};
    use crate::ssa::{model::*, verify::verify_program};
    for rooted in [false, true] {
        let (program, entry) = if rooted {
            unit_with_entry(&format!(
                "package app\nimport koven.algorithms.take\n{source}"
            ))
        } else {
            memory_unit_with_entry(source)
        };
        verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let scan = module
            .functions
            .iter()
            .find(|fun| fun.name.contains("scan"))
            .unwrap();
        let span_offset = source.find("return").unwrap() - source.find("fun scan").unwrap();
        let early = scan
            .blocks
            .iter()
            .find(|block| {
                block.terminator.as_ref().is_some_and(|term| {
                    let span = term.origin.span();
                    matches!(term.kind, TerminatorKind::Return { .. })
                        && span.end() - span.start() == "return".len()
                        && span.start().checked_sub(scan.origin.span().start()) == Some(span_offset)
                })
            })
            .expect("actual function return, not loop transfer");
        let ops = |block: &Block| {
            block
                .instructions
                .iter()
                .map(|id| &scan.instructions[id.index()].operation)
                .collect::<Vec<_>>()
        };
        let early_ops = ops(early);
        let early_end = early_ops
            .iter()
            .position(|op| matches!(op, Operation::RangeEnd { .. }))
            .expect("early descriptor retirement");
        let early_drop = early_ops
            .iter()
            .rposition(|op| matches!(op, Operation::Drop { .. }))
            .expect("early original owner");
        assert!(early_end >= 2);
        assert!(
            matches!(
                early_ops.get(early_end - 2..=early_drop).unwrap(),
                [Operation::BorrowEnd { loan: element },
                 Operation::BorrowEnd { loan: provider },
                 Operation::RangeEnd { source: descriptor, .. },
                 Operation::BorrowEnd { loan: original_source },
                 Operation::Drop { .. }]
                    if [element, provider, descriptor, original_source].into_iter()
                        .collect::<std::collections::HashSet<_>>().len() == 4
            ),
            "exact early element/provider/descriptor/source/owner order: {early_ops:?}"
        );
        if source.contains(r#"println("logged")"#) {
            let prints: Vec<_> = early_ops
                .iter()
                .enumerate()
                .filter(|(_, op)| {
                    matches!(
                        op,
                        Operation::PrintString { .. } | Operation::PrintLiteral { .. }
                    )
                })
                .collect();
            let [(printed, op)] = prints.as_slice() else {
                panic!("exact one prefix print: {early_ops:?}");
            };
            assert!(*printed < early_end - 2);
            if let Operation::PrintString { value } = **op {
                assert!(
                    early_ops[*printed + 1..early_end - 2]
                        .iter()
                        .any(|op| matches!(op, Operation::BorrowEnd { loan } if loan == value))
                );
            }
        } else {
            assert_eq!(
                early_ops
                    .iter()
                    .filter(|op| matches!(op, Operation::Drop { .. }))
                    .count(),
                1,
                "the iteration and Unit records denote one physical owner retirement",
            );
        }
        let call_named = |op: &Operation, name| {
            matches!(op, Operation::DirectCall { callee, .. }
            if module.function(*callee).unwrap().name.contains(name))
        };
        assert!(
            !early_ops
                .iter()
                .any(|op| call_named(op, "observe") || call_named(op, "consume"))
        );
        let observer = scan
            .blocks
            .iter()
            .find(|block| ops(block).iter().any(|op| call_named(op, "observe")))
            .unwrap();
        let normal = ops(observer);
        let observe = normal
            .iter()
            .position(|op| call_named(op, "observe"))
            .unwrap();
        let end = normal
            .iter()
            .position(|op| matches!(op, Operation::RangeEnd { .. }))
            .unwrap();
        let consume = normal
            .iter()
            .position(|op| call_named(op, "consume"))
            .unwrap();
        assert!(observe < end && end < consume);
        assert!(
            normal
                .iter()
                .all(|op| !matches!(op, Operation::Drop { .. }))
        );
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}

#[test]
fn named_range_loop_reuse_survives_provider_exhaustion_for_a_second_consumer() {
    use super::{
        EntityId, Operation, memory_unit_with_entry, named_range_loop_reuse, unit_with_entry,
        verify_program,
    };

    let source = named_range_loop_reuse::SOURCE;
    let mut failures = Vec::new();
    for rooted in [false, true] {
        let result = std::panic::catch_unwind(|| {
            if rooted {
                unit_with_entry(&format!(
                    "package app\nimport koven.algorithms.take\n{source}"
                ))
            } else {
                memory_unit_with_entry(source)
            }
        });
        let (program, entry) = match result {
            Ok(product) => product,
            Err(_) => {
                failures.push(rooted);
                continue;
            }
        };
        verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let main = module.function(entry).unwrap();
        let call = |name| {
            main.instructions
                .iter()
                .find_map(|i| match &i.operation {
                    Operation::DirectCall {
                        callee, arguments, ..
                    } if module.function(*callee).unwrap().name.contains(name) => {
                        Some((i.id, arguments.as_slice()))
                    }
                    _ => None,
                })
                .unwrap()
        };
        let (observe, [EntityId::Loan(observer)]) = call("observe") else {
            panic!("observer must receive a loan")
        };
        let (consume, [EntityId::Value(_)]) = call("consume") else {
            panic!("consumer must receive an owned value")
        };
        let range_ends: Vec<_> = main
            .instructions
            .iter()
            .filter_map(|i| match i.operation {
                Operation::RangeEnd { view, source } => Some((i.id, view, source)),
                _ => None,
            })
            .collect();
        let [(end_range, _, range_source)] = range_ends.as_slice() else {
            panic!("expected one descriptor retirement")
        };
        let block = main
            .blocks
            .iter()
            .find(|b| b.instructions.contains(&observe))
            .unwrap();
        let position = |id| {
            block
                .instructions
                .iter()
                .position(|&actual| actual == id)
                .unwrap()
        };
        let end_observer = main
            .instructions
            .iter()
            .find(|i| matches!(i.operation, Operation::BorrowEnd { loan } if loan == *observer))
            .unwrap()
            .id;
        assert!(position(observe) < position(end_observer));
        assert!(position(end_observer) < position(*end_range));
        assert!(position(*end_range) < position(consume));
        assert_ne!(observer, range_source);
        assert!(
            main.instructions
                .iter()
                .any(|i| matches!(i.operation, Operation::RangeElementPlace { .. }))
        );
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
    assert!(
        failures.is_empty(),
        "ordinary Unit lowering failed: rooted={failures:?}"
    );
}

#[test]
fn named_range_join_terminal_arm_native_preserves_disjoint_owner_routes() {
    for (then_returns, condition) in [(true, "true"), (false, "false")] {
        let source = terminal_join_source(then_returns, condition);
        assert_native_backing_lifetime(
            &source,
            "",
            Some(NativeLoopWatch {
                token: "return",
                transfers: 1,
                elements: None,
            }),
        );
        let other = if then_returns { "false" } else { "true" };
        let source = terminal_join_source(then_returns, other);
        assert_native_backing_lifetime(
            &source,
            "still live\nconsume entered\n",
            Some(NativeLoopWatch {
                token: "return",
                transfers: 0,
                elements: None,
            }),
        );
    }
}

fn terminal_join_source(then_returns: bool, condition: &str) -> String {
    let arms = if then_returns {
        "{ return } else { mark(2) }"
    } else {
        "{ mark(1) } else { return }"
    };
    format!(
        r#"
fun observe(part: View<Int>): Unit {{
    if (part.size == 1) {{ println("still live") }}
}}
fun consume(own xs: List<Int>): Unit {{
    if (xs.size == 2) {{ println("owner") }}
}}
fun mark(n: Int): Unit {{}}
fun scan(flag: Boolean): Unit {{
    val xs = listOf(7, 9)
    borrow val part = take(xs, 1)
    if (flag) {arms}
    observe(part)
    consume(xs)
}}
fun main(): Unit {{ scan({condition}) }}
"#
    )
}

const NAMED_TERMINAL_OTHER: &str = r#"package app
        import koven.algorithms.take
        fun mark(n: Int): Unit { if (n == 2) { println("normal") } }
        fun observe(part: View<Int>): Unit {
            if (part.size == 1) { println("still live") }
        }
        fun consume(own list: List<Int>): Unit {
            if (list.size == 1) { println("other") } else { println("backing") }
        }
        fun run(flag: Boolean): Unit {
            val other = listOf(4)
            val backing = listOf(7, 9)
            borrow val part = take(backing, 1)
            if (flag) { consume(other); return } else { mark(2) }
            observe(part)
            consume(backing)
        }
        fun main(): Unit {
            run(true); println("early returned")
            run(false); println("normal returned")
        }"#;

#[test]
fn named_range_terminal_arm_moves_only_the_independent_list_before_backing_end() {
    use super::{EntityId, Operation, TerminatorKind, unit_with_provider_order};
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};

    for reverse in [false, true] {
        let (program, entry) = unit_with_provider_order(NAMED_TERMINAL_OTHER, "", reverse);
        let module = program.module(entry.module()).unwrap();
        let run = module
            .functions
            .iter()
            .find(|f| f.name.contains("run"))
            .unwrap();
        let root_owners: Vec<_> = run
            .instructions
            .iter()
            .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::ContainerConstruct { .. }, [EntityId::Value(owner)]) => Some(*owner),
                _ => None,
            })
            .collect();
        let [other, backing] = root_owners.as_slice() else {
            panic!("two independent real List allocations");
        };
        assert_ne!(other, backing);
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &run.blocks[0].terminator.as_ref().unwrap().kind
        else {
            panic!("real Boolean fork");
        };
        let actions = |from: &super::Edge| {
            let mut selected = Vec::new();
            let mut edge = from;
            let mut seen = std::collections::BTreeSet::new();
            let mut alias = std::collections::BTreeMap::new();
            let actual = |id, aliases: &std::collections::BTreeMap<_, _>| {
                aliases.get(&id).copied().unwrap_or(id)
            };
            while seen.insert(edge.target) {
                let block = run.block(edge.target).unwrap();
                for (&param, &arg) in block.parameters.iter().zip(&edge.arguments) {
                    alias.insert(param, actual(arg, &alias));
                }
                for id in &block.instructions {
                    let action = match &run.instruction(*id).unwrap().operation {
                        Operation::RangeEnd { .. } => "range",
                        Operation::Drop { owner } => {
                            match actual(EntityId::Value(*owner), &alias) {
                                EntityId::Value(id) if id == *other => "drop-other",
                                EntityId::Value(id) if id == *backing => "drop-backing",
                                _ => panic!("unexpected owner drop"),
                            }
                        }
                        Operation::DirectCall {
                            callee, arguments, ..
                        } => {
                            let name = &module.function(*callee).unwrap().name;
                            if name.contains("observe") {
                                assert!(matches!(arguments.as_slice(), [EntityId::Loan(_)]));
                                "observe"
                            } else if name.contains("consume") {
                                let [argument] = arguments.as_slice() else {
                                    panic!("one actual owner argument");
                                };
                                match actual(*argument, &alias) {
                                    EntityId::Value(id) if id == *other => "consume-other",
                                    EntityId::Value(id) if id == *backing => "consume-backing",
                                    _ => panic!("unexpected owner move"),
                                }
                            } else {
                                continue;
                            }
                        }
                        _ => continue,
                    };
                    selected.push(action);
                }
                match &block.terminator.as_ref().unwrap().kind {
                    TerminatorKind::Branch(next) => edge = next,
                    TerminatorKind::Return { .. } => return selected,
                    effect => panic!("unexpected branch after the exact fork: {effect:?}"),
                }
            }
            panic!("unexpected cycle after the exact fork");
        };
        assert_eq!(
            actions(when_true),
            ["consume-other", "range", "drop-backing"]
        );
        assert_eq!(
            actions(when_false),
            ["drop-other", "observe", "range", "consume-backing"]
        );
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if !reverse {
            let output = run_counted_allocations_in_order(&llvm, &[0, 1, 2, 3]);
            assert_success(
                &output,
                b"other\nearly returned\nnormal\nstill live\nbacking\nnormal returned\n",
            );
        }
    }
}

#[path = "named_range_terminal_independent_recovery.rs"]
mod named_range_terminal_independent_recovery;

#[path = "named_range_loop_observers.rs"]
mod loop_observers;

#[path = "named_derived_range_break.rs"]
mod derived_break;

#[test]
fn adjacent_named_range_loop_blocks_both_lower_and_verify() {
    use super::{memory_unit_with_entry, unit_with_entry, verify_program};
    let source = r#"
fun observe(part: View<Int>): Unit {
    if (part.size == 1) { println("still live") }
}
fun consume(own xs: List<Int>): Unit {
    if (xs.size == 2) { println("owner") }
}
fun main(): Unit {
    block {
        val xs1 = listOf(7, 9)
        borrow val part1 = take(xs1, 1)
        for (item in part1) {
            if (item == 7) { println("first") }
        }
        observe(part1)
        consume(xs1)
    }
    block {
        val xs2 = listOf(7, 9)
        borrow val part2 = take(xs2, 1)
        for (item in part2) {
            if (item == 7) { println("second") }
        }
        observe(part2)
        consume(xs2)
    }
}
"#;
    for rooted in [false, true] {
        let (program, entry) = if rooted {
            unit_with_entry(&format!(
                "package app\nimport koven.algorithms.take\n{source}"
            ))
        } else {
            memory_unit_with_entry(source)
        };
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}

#[test]
fn named_range_loop_reuse_ast_verification_rejects_mismatched_if_and_observer() {
    use crate::ssa::{
        borrow_result_support::verified_named_range_loop_reuse_control,
        lower_frontend_tests::map_result_tests::loop_owner_tests::unit_identity::UnitSource,
    };
    use lang_frontend::{
        ownership_checking::UnitPreflightFacts, parser::Expression, type_checking::UnitExpressionId,
    };

    let text = format!(
        "{}\n{SOURCE}",
        include_str!("../../../../lang-std/koven/algorithms/ranges.ko")
            .strip_prefix("package koven.algorithms\n")
            .unwrap()
    );
    let analysis =
        UnitSource::analyze_with_type_environment("trusted.ko", &text, |sources, source, types| {
            types.authorize_range_source(sources, source).unwrap();
            types
                .authorize_range_extension_source(sources, source)
                .unwrap();
        })
        .unwrap();
    analysis.assert_frontend_clean();
    let file = analysis.parsed();
    let [source] = analysis.names().names().index().source_units() else {
        panic!("one original MemoryDocument");
    };
    let unit = source.id();
    let controls: Vec<_> = analysis
        .ownership()
        .named_range_loop_reuse_receipts()
        .into_values()
        .collect();
    let [receipt] = controls.as_slice() else {
        panic!("expected one pre-checked named Range loop reuse receipt");
    };
    let receipt = *receipt;

    assert_eq!(
        verified_named_range_loop_reuse_control(
            file,
            unit,
            receipt.loop_statement(),
            receipt.body_control(),
            receipt.end_statement(),
            receipt.observer(),
        ),
        Some(receipt.body_control().expression().index())
    );

    // Swapping body_control to another `if` in the same source file must be rejected.
    let other_if = file
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| {
            (matches!(node.payload(), Expression::If { .. })
                && id != receipt.body_control().expression())
            .then_some(UnitExpressionId::new(unit, id))
        })
        .expect("another if expression in the same source file");
    assert_eq!(
        verified_named_range_loop_reuse_control(
            file,
            unit,
            receipt.loop_statement(),
            other_if,
            receipt.end_statement(),
            receipt.observer(),
        ),
        None
    );

    // Swapping observer to another call expression in the same source file must be rejected.
    let other_call = file
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| {
            (matches!(node.payload(), Expression::Call { .. })
                && id != receipt.observer().expression())
            .then_some(UnitExpressionId::new(unit, id))
        })
        .expect("another call expression in the same source file");
    assert_eq!(
        verified_named_range_loop_reuse_control(
            file,
            unit,
            receipt.loop_statement(),
            receipt.body_control(),
            receipt.end_statement(),
            other_call,
        ),
        None
    );
}
