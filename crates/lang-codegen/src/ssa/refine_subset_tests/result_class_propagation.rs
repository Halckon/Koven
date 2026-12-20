//! By-value `?` extracts a concrete class only by consuming the whole Result.
use super::*;
use crate::ssa::model::{Block, EntityId, Function, TerminatorKind};

#[test]
fn owned_result_class_propagation_refines_with_tagged_take_and_explode() {
    const SOURCE: &str = r#"
package p
class Token(val value: Int)
fun make(ok: Boolean): Result<Token, String> {
    if (ok) { return Ok(Token(7)) }
    return Err("failed")
}
fun f(ok: Boolean): Result<Int, String> {
    val carrier = make(ok)
    val t = carrier?
    return Ok(t.value)
}
"#;
    assert_owned_result_refine(SOURCE);
}

#[test]
fn owned_result_value_class_success_refines_both_move_only_payloads() {
    const SOURCE: &str = r#"
package p
class Guard(val code: Int)
class Failure(val code: Int)
fun done(): Unit {}
value class Lease(private val guard: Guard) {
    own fun finish(): Result<Unit, Failure> { return Ok(done()) }
}
fun f(own carrier: Result<Lease, Failure>): Result<Unit, Failure> {
    val lease = carrier?
    return lease.finish()
}
"#;
    assert_owned_result_refine(SOURCE);
}

/// SPEC-0947：frontend 不为无状态 `object` 接收者临时值规划 drop；Refine 也不得把它
/// 登记为待清理临时值，否则同一函数里的 `?` 会被失败边保守门误拒为 UnsupportedNode。
#[test]
fn object_member_call_and_propagation_share_the_refine_route() {
    for body in [
        "val t = Gate.read(1)?\n    return Ok(t + 1)",
        "val x = Gate.read(1)\n    val t = x?\n    return Ok(t)",
        "val y = Gate.read(1)\n    val t = plain()?\n    return Ok(t)",
    ] {
        let source = format!(
            "package p\nobject Gate {{ fun read(v: Int): Result<Int, Int> = Ok(v) }}\nfun plain(): Result<Int, Int> = Err(2)\nfun f(): Result<Int, Int> {{\n    {body}\n}}\n"
        );
        lower_owned_result_refine(&source);
    }
}

#[test]
fn result_propagation_preserves_or_drops_nested_interpolation_prefixes_per_edge() {
    use crate::ssa::model::Edge;

    // Both accumulators own dynamic text before the split. Failure must free the inner
    // one first, while success appends to each one without dropping either prefix.
    let source = r#"package p
fun f(own input: Result<Int, String>, n: Int): Result<String, String> {
    return Ok("outer=${n}${"inner=${n}${input?}"}")
}
"#;
    for source in [source, &source.replace("Result<Int", "Result<String")] {
        let function = lower_owned_result_refine(source);
        let entry = &function.blocks[0];
        let prefixes: Vec<_> = entry
            .instructions
            .iter()
            .map(|id| function.instruction(*id).unwrap())
            .filter(|i| matches!(i.operation, Operation::StringAppend { .. }))
            .map(|i| i.results[0])
            .collect();
        assert_eq!(prefixes.len(), 2);
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &entry.terminator.as_ref().unwrap().kind
        else {
            panic!("expected a split on the Result tag");
        };
        let follow = |edge: &Edge, owners: &mut [EntityId]| {
            let block = function.block(edge.target).unwrap();
            for owner in owners {
                let index = edge
                    .arguments
                    .iter()
                    .position(|arg| *arg == *owner)
                    .unwrap();
                *owner = block.parameters[index];
            }
            block
        };
        for (edge, success) in [(when_true, true), (when_false, false)] {
            let mut expected: Vec<_> = prefixes.iter().rev().copied().collect();
            let mut block = follow(edge, &mut expected);
            // A different success type requires confirming Err before taking the error payload.
            if !success
                && let TerminatorKind::Conditional { when_true, .. } =
                    &block.terminator.as_ref().unwrap().kind
            {
                block = follow(when_true, &mut expected);
            }
            let consumed: Vec<_> = block
                .instructions
                .iter()
                .filter_map(|id| match function.instruction(*id).unwrap().operation {
                    Operation::StringAppend { owner, .. } if success => {
                        Some(EntityId::Value(owner))
                    }
                    Operation::Drop { owner } if !success => Some(EntityId::Value(owner)),
                    _ => None,
                })
                .filter(|owner| expected.contains(owner))
                .collect();
            assert_eq!(consumed, expected, "{source}");
        }
    }
}

#[test]
fn result_propagation_of_long_uses_the_same_display_path_with_and_without_a_prefix() {
    let source = r#"package p
fun f(own input: Result<Long, String>): Result<String, String> = Ok("value=${input?}")
"#;
    lower_owned_result_refine(&source.replace("value=", ""));
    lower_owned_result_refine(source);
}

#[test]
fn result_exit_ends_an_earlier_borrowed_success_before_dropping_its_string() {
    let source = r#"package p
fun use(a: String, b: String): String = a + b
fun f(own a: Result<String, String>, own b: Result<String, String>): Result<String, String> {
    return Ok(use(a?, b?))
}
"#;
    assert_result_exit_drops_first_string_argument(source);
}

#[test]
fn result_exit_ends_the_clone_argument_before_dropping_its_owner() {
    assert_result_exit_drops_first_string_argument(
        r#"package p
fun use(a: String, b: String): String = a + b
fun f(a: String, own b: Result<String, String>): Result<String, String> {
    return Ok(use(((a.clone())), b?))
}
"#,
    );
}

fn assert_result_exit_drops_first_string_argument(source: &str) {
    let function = lower_owned_result_refine(source);
    let [success, failure] = propagation_loan_edges(&function);
    for ((block, string, argument), expected) in [
        (success, &["dispatch", "end", "drop"][..]),
        (failure, &["end", "drop"][..]),
    ] {
        let events = block.instructions.iter().filter_map(|id| {
            match &function.instruction(*id).unwrap().operation {
                Operation::DirectCall { arguments, .. } => {
                    assert_eq!(arguments[0], argument);
                    Some("dispatch")
                }
                Operation::BorrowEnd { loan } if EntityId::Loan(*loan) == argument => Some("end"),
                Operation::Drop { owner } if EntityId::Value(*owner) == string => Some("drop"),
                _ => None,
            }
        });
        assert_eq!(events.collect::<Vec<_>>(), expected);
    }
}

#[test]
fn method_propagation_keeps_the_receiver_and_the_earlier_success_on_the_right_edges() {
    let source = r#"package p
class Joiner { fun join(a: String, b: String): String = a + b }
fun f(own x: Result<String, String>, own y: Result<String, String>): Result<String, String> {
    val j = Joiner()
    return Ok(j.join(b = x?, a = y?))
}
"#;
    let inout = source.replace("fun join", "inout fun join");
    let (result, routed) = route_result(&inout);
    assert!(!routed, "an exclusive reservation needs its own proof");
    assert!(matches!(
        result,
        Err(LoweringError {
            kind: crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode,
            ..
        })
    ));

    assert_method_propagation_edges(source);
    let temporary = source
        .replace("val j = Joiner()", "")
        .replace("j.join", "Joiner().join");
    assert_method_propagation_edges(&temporary);
}

fn assert_method_propagation_edges(source: &str) {
    let function = lower_owned_result_refine(source);
    let [
        (second, owner, receiver),
        (early, early_owner, early_receiver),
    ] = propagation_loan_edges(&function);
    let cleanup = |block: &Block| {
        block
            .instructions
            .iter()
            .filter_map(|id| match function.instruction(*id).unwrap().operation {
                Operation::BorrowEnd { loan } => Some(EntityId::Loan(loan)),
                Operation::Drop { owner } => Some(EntityId::Value(owner)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // The first failure also drops the still-unconsumed second Result.
    let early_cleanup = cleanup(early);
    assert_eq!(early_cleanup.len(), 3);
    assert_eq!(&early_cleanup[..2], &[early_receiver, early_owner]);
    let argument = |block: &Block| {
        let mut owner = None;
        for &id in &block.instructions {
            let instruction = function.instruction(id).unwrap();
            match instruction.operation {
                Operation::RootPlace { owner: value } => owner = Some(EntityId::Value(value)),
                Operation::BorrowBegin { .. } => return (owner.unwrap(), instruction.results[0]),
                _ => {}
            }
        }
        panic!("the success payload must be borrowed")
    };
    let (text, first) = argument(second);
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &second.terminator.as_ref().unwrap().kind
    else {
        panic!("second Result tag test")
    };
    for (edge, success) in [(when_false, false), (when_true, true)] {
        let block = function.block(edge.target).unwrap();
        let [owner, receiver, text, first] = [owner, receiver, text, first]
            .map(|id| block.parameters[edge.arguments.iter().position(|arg| *arg == id).unwrap()]);
        let mut calls = block.instructions.iter().filter_map(|id| {
            match &function.instruction(*id).unwrap().operation {
                Operation::DirectCall {
                    receiver,
                    arguments,
                    ..
                } => Some((*receiver, arguments)),
                _ => None,
            }
        });
        if success {
            let (second_text, last) = argument(block);
            let (actual, arguments) = calls.next().unwrap();
            assert_eq!(actual, Some(receiver));
            assert_eq!(arguments, &[last, first]);
            assert_eq!(
                cleanup(block),
                [last, first, receiver, second_text, text, owner]
            );
        } else {
            assert_eq!(cleanup(block), [first, receiver, text, owner]);
        }
        assert!(calls.next().is_none());
    }
}

#[test]
fn result_exit_ends_the_element_and_source_loans_before_return() {
    let source = r#"package p
fun read(item: Int): Result<Int, String> = Ok(item)
fun f(values: List<Int>): Result<Int, String> {
    for (item in values) { val n = read(item)?; println("${item}=${n}") }
    return Ok(9)
}
"#;
    let function = lower_owned_result_refine(source);
    let [success, failure] = propagation_loan_edges(&function);
    for ((block, provider, element), continued) in [(success, true), (failure, false)] {
        let ends = block.instructions.iter().filter_map(|id| {
            match function.instruction(*id).unwrap().operation {
                Operation::BorrowEnd { loan }
                    if [provider, element].contains(&EntityId::Loan(loan)) =>
                {
                    Some(EntityId::Loan(loan))
                }
                _ => None,
            }
        });
        if continued {
            assert!(ends.eq([element]));
            assert!(matches!(&block.terminator.as_ref().unwrap().kind,
                TerminatorKind::Branch(edge) if edge.arguments.contains(&provider)));
        } else {
            assert!(ends.eq([element, provider]));
            assert!(matches!(
                block.terminator.as_ref().unwrap().kind,
                TerminatorKind::Return { .. }
            ));
        }
    }
}

/// Follow the first shared loan and its owner across the Result tag test.
/// A block parameter has a fresh identity even when the same loan is still live.
fn propagation_loan_edges(function: &Function) -> [(&Block, EntityId, EntityId); 2] {
    let borrow = function
        .instructions
        .iter()
        .find(|i| matches!(i.operation, Operation::BorrowBegin { .. }))
        .unwrap();
    let split = function.block(borrow.block).unwrap();
    let owner = split
        .instructions
        .iter()
        .find_map(|id| match function.instruction(*id).unwrap().operation {
            Operation::RootPlace { owner } => Some(EntityId::Value(owner)),
            Operation::ContainerElementPlace { owner, .. } => Some(owner),
            _ => None,
        })
        .unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &split.terminator.as_ref().unwrap().kind
    else {
        panic!("expected a Result split")
    };
    [when_true, when_false].map(|edge| {
        let block = function.block(edge.target).unwrap();
        let rebase = |id| block.parameters[edge.arguments.iter().position(|x| *x == id).unwrap()];
        (block, rebase(owner), rebase(borrow.results[0]))
    })
}

#[test]
fn result_exit_in_an_argument_only_retires_the_matching_temporary_provider() {
    let source = r#"package p
fun read(item: Int): Result<String, String> = Ok("r${item}")
fun consult(values: List<Int>, text: String): String = "size ${values.size} ${text}"
fun join(a: String, b: String): String = a + b
fun f(own first: Result<String, String>, flag: Boolean): Result<String, String> {
    return Ok(join(first?, if (flag) {
        for (item in listOf(1, 2)) {
            val a = read(item)?
            val b = read(item)?
            println(a)
            println(b)
        }
        read(3)?
    } else "skip"))
}
"#;
    assert_argument_provider_cleanup(source, "listOf(1, 2)", &["end", "end"]);
    let grouped = source.replace("in listOf(1, 2)", "in ((listOf(1, 2)))");
    assert_argument_provider_cleanup(&grouped, "((listOf(1, 2)))", &["end", "end"]);
    let map = source.replace(
        "item in listOf(1, 2)",
        "(key, item) in ((mapOf<Int, Int>()))",
    );
    assert_argument_provider_cleanup(&map, "mapOf<Int, Int>()", &["end", "end", "end"]);
}

fn assert_argument_provider_cleanup(source: &str, owner: &str, loan_ends: &[&str]) {
    use crate::ssa::model::Origin;

    let function = lower_owned_result_refine(source);
    let mut failed_iterations = 0;
    let mut failed_after_loop = 0;
    for block in &function.blocks {
        if !matches!(
            block.terminator.as_ref().unwrap().kind,
            TerminatorKind::Return { .. }
        ) {
            continue;
        }
        let events: Vec<_> = block
            .instructions
            .iter()
            .filter_map(|id| {
                let instruction = function.instruction(*id).unwrap();
                match (&instruction.operation, &instruction.origin) {
                    (Operation::BorrowEnd { .. }, _) => Some("end"),
                    (Operation::Drop { .. }, Origin::Source(span)) => {
                        Some(&source[span.start()..span.end()])
                    }
                    _ => None,
                }
            })
            .collect();
        if events.contains(&owner) {
            // Pending argument first, then components and source. The second
            // failure also drops the first local before leaving the loop.
            assert_eq!(events[0], "end");
            let prefix = events.strip_suffix(&[owner, "first?"]).expect("drop order");
            assert!(prefix[1..].ends_with(loan_ends), "{events:?}");
            failed_iterations += 1;
        } else if events == ["end", "first?"] {
            // The later failure still owes the call prefix, never the exhausted source.
            failed_after_loop += 1;
        }
    }
    assert_eq!(failed_iterations, 2);
    assert_eq!(failed_after_loop, 1);

    let unrelated = source.replace(
        "val b = read(item)?",
        "val b = consult(listOf(3), read(item)?)",
    );
    let (result, routed) = route_result(&unrelated);
    assert!(!routed, "a sibling temporary needs its own loan proof");
    assert!(matches!(
        result,
        Err(LoweringError {
            kind: crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode,
            ..
        })
    ));
}

#[test]
fn result_exit_qualifies_jumps_only_on_the_same_temporary_provider() {
    let source = r#"package p
fun read(item: Int): Result<String, String> = Ok("v${item}")
fun join(a: String, b: String): String = a + b
fun f(own first: Result<String, String>, stop: Int): Result<String, String> {
    return Ok(join(first?, if (stop > 0) {
        for (item in listOf(1, 2)) {
            if (stop == item) { break }
            val text = read(item)?
            println(text)
            if (stop == 3) { return Err("early") }
        }
        "ok"
    } else "skip"))
}
"#;
    // The propagation is reachable after one transfer and before another.
    // Neither transfer may qualify an inner provider with no propagation.
    for jump in ["break", r#"return Err("nested")"#] {
        let nested = source.replace("break", &format!("for (_ in listOf(3)) {{ {jump} }}"));
        let (_, routed) = route_result(&nested);
        assert!(
            !routed,
            "the outer exit must not authorize the nested {jump}"
        );
    }
    lower_owned_result_refine(source);
}

#[test]
fn result_exit_qualifies_only_its_own_reachable_temporary_iteration() {
    for body in [
        r#"for (item in listOf(1)) { return Ok(item) }"#,
        r#"for (item in listOf(1)) { return Ok(item); val dead = read()? }"#,
        r#"for (item in listOf(1)) { val cb: () -> Result<Int, String> = { Ok(read()?) } }"#,
        r#"for (_ in listOf(1)) { println("plain") }; for (_ in listOf(2)) { val n = read()? }"#,
    ] {
        let source = format!(
            "package p\nfun read(): Result<Int, String> = Ok(1)\n\
             fun f(): Result<Int, String> {{ {body}; return Ok(0) }}\n"
        );
        let (_, routed) = route_result(&source);
        assert!(
            !routed,
            "no propagation exit for the first provider: {body}"
        );
    }
}

#[test]
fn result_exit_ends_both_map_loans_in_reverse_order_and_releases_only_its_source() {
    let source = r#"package p
fun read(): Result<Int, String> = Ok(1)
fun f(values: Map<Int, Int>): Result<Int, String> {
    for ((key, value) in values) { val n = read()?; println("${key}:${value}=${n}") }
    return Ok(0)
}
"#;
    let function = lower_owned_result_refine(source);
    let (split, key, source, cursor) = function
        .instructions
        .iter()
        .find_map(|i| match i.operation {
            Operation::MapIterationKeyLoan { source, cursor } => {
                Some((i.block, i.results[0], source, cursor))
            }
            _ => None,
        })
        .unwrap();
    let value = function
        .instructions
        .iter()
        .find(|i| matches!(i.operation, Operation::MapIterationValueLoan { .. }))
        .unwrap();
    assert_eq!(value.block, split);
    assert_eq!(
        value.operation,
        Operation::MapIterationValueLoan { source, cursor }
    );
    let split = function.block(split).unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &split.terminator.as_ref().unwrap().kind
    else {
        panic!("expected a Result split")
    };
    for (edge, success) in [(when_true, true), (when_false, false)] {
        let block = function.block(edge.target).unwrap();
        let [provider, key, value] = [EntityId::Loan(source), key, value.results[0]]
            .map(|id| block.parameters[edge.arguments.iter().position(|arg| *arg == id).unwrap()]);
        let events = block.instructions.iter().filter_map(|id| {
            match function.instruction(*id).unwrap().operation {
                Operation::BorrowEnd { loan }
                    if [provider, key, value].contains(&EntityId::Loan(loan)) =>
                {
                    Some(("end", EntityId::Loan(loan)))
                }
                Operation::MapIterationNext { source, .. } => {
                    Some(("next", EntityId::Loan(source)))
                }
                _ => None,
            }
        });
        let last = if success { "next" } else { "end" };
        assert_eq!(
            events.collect::<Vec<_>>(),
            [("end", value), ("end", key), (last, provider)]
        );
        if success {
            assert!(matches!(&block.terminator.as_ref().unwrap().kind,
                TerminatorKind::Branch(edge) if edge.arguments.contains(&provider)));
        } else {
            assert!(matches!(
                block.terminator.as_ref().unwrap().kind,
                TerminatorKind::Return { .. }
            ));
        }
    }
}

#[test]
fn result_exit_needs_a_shared_propagation_to_admit_a_mixed_provider_return() {
    let source = r#"package p
fun read(n: Int): Result<Int, String> = Ok(n)
fun f(rows: Map<Int, Int>, list: List<Int>, stop: Boolean): Result<Int, String> {
    for ((key, value) in rows) {
        val n = read(value)?
        for (item in list) {
            if (stop) { return Ok(item) }
        }
    }
    return Ok(0)
}
"#;
    let (result, routed) = route_result(source);
    assert!(
        !routed,
        "the outer propagation does not cover the inner loop"
    );
    assert!(matches!(
        result,
        Err(LoweringError {
            kind: crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode,
            ..
        })
    ));
    let joint = source.replace("if (stop)", "val m = read(item)?; if (stop)");
    lower_owned_result_refine(&joint);
    let sibling = joint.replace(
        "val n = read(value)?",
        "for (other in list) { if (stop) { return Ok(other) } }",
    );
    assert!(
        !route_result(&sibling).1,
        "a sibling loop has its own exits"
    );
    let late = source.replace(
        "return Ok(item) }",
        "return Ok(item) }; val m = read(item)?",
    );
    lower_owned_result_refine(&late);
}

#[test]
fn result_exit_in_map_still_rejects_a_source_with_an_active_nullable_view() {
    let source = r#"package p
fun read(): Result<Int, String> = Ok(1)
fun f(own values: Map<Int, Int>?): Result<Int, String> {
    if (values != null) {
        for ((key, value) in values) { val n = read()? }
    }
    return Ok(0)
}
"#;
    let (result, _) = route_result(source);
    let Err(error) = result else {
        panic!("the source view needs separate cleanup proof")
    };
    assert_eq!(
        error.kind,
        crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode
    );
    let span = error.span.unwrap();
    assert_eq!(&source[span.start()..span.end()], "read()?");
}

fn assert_owned_result_refine(source: &str) {
    let function = lower_owned_result_refine(source);
    let taken: Vec<_> = function
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::TaggedTake { .. }))
        .collect();
    assert_eq!(
        taken.len(),
        2,
        "both distinct active cases take the carrier"
    );
    for take in taken {
        let [EntityId::Value(payload)] = take.results.as_slice() else {
            panic!("tagged take must produce the active aggregate");
        };
        assert!(function.instructions.iter().any(|i| {
            matches!(i.operation, Operation::AggregateExplode { aggregate } if aggregate == *payload)
        }));
    }
}

fn route_result(source: &str) -> (Result<Program, LoweringError>, bool) {
    let mut sources = SourceMap::new();
    let (result_id, std_result) = parsed(
        &mut sources,
        "result.ko",
        include_str!("../../../../lang-std/koven/core/result.ko"),
    );
    let (source_id, file) = parsed(&mut sources, "p/main.ko", source);
    let inputs = [
        SourceUnitInput::new("std", "koven/core/result.ko", result_id, &std_result),
        SourceUnitInput::new("root", "p/main.ko", source_id, &file),
    ];
    let (mut name_environment, type_environment) = standard_environments();
    name_environment
        .authorize_builtin_source(&sources, result_id)
        .unwrap();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    let entry = declaration(&names, "p", "f");
    let (result, routed) = observe_routing(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &type_environment,
            &typed,
            &owned,
            entry,
        )
    });
    (
        result.map(|(program, _)| program),
        routed.iter().any(|name| name.starts_with("koven.p.f.d")),
    )
}

/// 走普通 Unit → Refine 路由，校验 SSA 与 LLVM，返回入口函数 `f`。
fn lower_owned_result_refine(source: &str) -> Function {
    let (result, routed) = route_result(source);
    assert!(routed, "expected Refine: {:?}", result.as_ref().err());
    let program = result.expect("lowering must succeed");
    crate::ssa::verify::verify_program(&program).expect("tagged ownership verifies");
    crate::llvm::render_verified_program(&program).expect("program lowers to LLVM");
    program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .expect("entry")
        .clone()
}
