use crate::test_support::diagnostics::assert_text_eq;
use lang_frontend::{
    name_resolution::SourceUnitInput,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    source::SourceMap,
    type_checking::standard_environments,
};

use super::{
    model::{Operation, TerminatorKind},
    render::render_program,
    unit_lower::lower_scalar_unit_with_entry,
    unit_lower_test_support::{analyze, declaration, parsed},
};

#[test]
fn jump_free_while_carries_a_string_owner_on_a_deterministic_backedge() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         fun sink(own input: String): Unit {}\n\
         fun spin(own flag: Boolean, own text: String): Unit {\n\
             while (flag) {\n\
                 if (flag) {} else {\n\
                     val done = sink(text)\n\
                     return\n\
                 }\n\
             }\n\
         }",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): Unit { val done = p.spin(false, \"carried\") }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let reversed = [inputs[1], inputs[0]];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    assert!(owned.ownership().drops().iter().any(|fact| {
        matches!(fact.point(), UnitDropPoint::LoopExit(_))
            && matches!(fact.target(), UnitDropTarget::Named(_))
            && sources
                .slice(fact.value_origin())
                .is_ok_and(|name| name == "text")
    }));
    let entry = declaration(&names, "q", "entry");

    let (forward, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        entry,
    )
    .expect("jump-free while lowers to verified SSA");
    let (backward, _) = lower_scalar_unit_with_entry(
        &sources,
        &reversed,
        &names,
        &type_environment,
        &typed,
        &owned,
        entry,
    )
    .expect("source permutation preserves while SSA");
    assert_text_eq!(render_program(&forward), render_program(&backward));

    let spin = forward.modules[0]
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.spin.d"))
        .expect("spin function exists");
    let (header, when_true, when_false) = spin
        .blocks
        .iter()
        .find_map(|block| match &block.terminator.as_ref()?.kind {
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } => Some((block.id, when_true, when_false)),
            _ => None,
        })
        .expect("while has one conditional header");
    assert_eq!(
        spin.block(header).expect("header exists").parameters.len(),
        2
    );
    assert_eq!(when_true.arguments.len(), 2);
    let entry_block = spin.entry_block().expect("spin has an entry block");
    assert!(spin.blocks.iter().any(|block| matches!(
        block.terminator.as_ref().map(|terminator| &terminator.kind),
        Some(TerminatorKind::Branch(edge))
            if block.id != entry_block && edge.target == header && edge.arguments.len() == 2
    )));
    assert!(matches!(
        spin.block(when_false.target)
            .and_then(|block| block.terminator.as_ref())
            .map(|terminator| &terminator.kind),
        Some(TerminatorKind::Return { .. })
    ));
    assert_eq!(
        forward.modules[0]
            .functions
            .iter()
            .flat_map(|function| function.instructions.iter())
            .filter(|instruction| matches!(instruction.operation, Operation::Drop { .. }))
            .count(),
        2,
        "the return path transfers to sink and the outer false path consumes LoopExit"
    );
}

#[test]
fn while_zero_iteration_exit_drops_the_owner_not_returned_by_the_body() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         fun sink(own input: String): Unit {}\n\
         fun route(own flag: Boolean, own text: String): Unit {\n\
             while (flag) {\n\
                 val done = sink(text)\n\
                 return\n\
             }\n\
         }",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): Unit { val done = p.route(false, \"exit\") }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    assert!(owned.ownership().drops().iter().any(|fact| {
        matches!(fact.point(), UnitDropPoint::LoopExit(_))
            && matches!(fact.target(), UnitDropTarget::Named(_))
            && sources
                .slice(fact.value_origin())
                .is_ok_and(|name| name == "text")
    }));

    let (program, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration(&names, "q", "entry"),
    )
    .expect("while return and zero-iteration exit discharge the owner once per path");
    assert_eq!(
        program.modules[0]
            .functions
            .iter()
            .flat_map(|function| function.instructions.iter())
            .filter(|instruction| matches!(instruction.operation, Operation::Drop { .. }))
            .count(),
        2,
        "sink drops on the true path and LoopExit drops on the false path"
    );
}

#[test]
fn while_break_and_continue_drop_body_local_owners_before_their_edges() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         fun sink(own input: String): Unit {}\n\
         fun route(own flag: Boolean, own text: String): Unit {\n\
             while (flag) {\n\
                 val breakLocal = \"break\"\n\
                 val continueLocal = \"continue\"\n\
                 if (flag) {\n\
                     val moved = sink(breakLocal)\n\
                     continue\n\
                 } else {\n\
                     val moved = sink(continueLocal)\n\
                     break\n\
                 }\n\
             }\n\
             val finalValue = sink(text)\n\
         }",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): Unit { val done = p.route(false, \"outer\") }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    assert_eq!(
        owned
            .ownership()
            .drops()
            .iter()
            .filter(|fact| {
                matches!(fact.point(), UnitDropPoint::ControlTransfer(_))
                    && matches!(fact.target(), UnitDropTarget::Named(_))
                    && sources
                        .slice(fact.value_origin())
                        .is_ok_and(|name| matches!(name, "breakLocal" | "continueLocal"))
            })
            .count(),
        2
    );

    let (program, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration(&names, "q", "entry"),
    )
    .expect("break and continue lower after cleaning their body-local owner");
    let route = program.modules[0]
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.route.d"))
        .expect("route function exists");
    let header = match &route
        .blocks
        .first()
        .and_then(|block| block.terminator.as_ref())
        .expect("route entry branches to while header")
        .kind
    {
        TerminatorKind::Branch(edge) => edge.target,
        _ => panic!("route entry must be the while preheader"),
    };
    assert!(route.blocks.iter().any(|block| matches!(
        block.terminator.as_ref().map(|terminator| &terminator.kind),
        Some(TerminatorKind::Branch(edge))
            if block.id != route.entry_block().expect("entry exists")
                && edge.target == header
                && edge.arguments.len() == 2
    )));
    assert_eq!(
        program.modules[0]
            .functions
            .iter()
            .flat_map(|function| function.instructions.iter())
            .filter(|instruction| matches!(instruction.operation, Operation::Drop { .. }))
            .count(),
        3,
        "both jumps drop one local and sink owns all delivered String values"
    );
}

#[test]
fn bare_loop_break_reaches_the_following_function_exit_without_a_fake_condition() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\nfun stop(own text: String): Unit { loop { break } }",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): Unit { val done = p.stop(\"stop\") }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);

    let (program, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration(&names, "q", "entry"),
    )
    .expect("bare loop break lowers to a verified exit");
    let stop = program.modules[0]
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.stop.d"))
        .expect("stop function exists");
    assert_eq!(
        stop.blocks
            .iter()
            .filter_map(|block| block.terminator.as_ref())
            .filter(|terminator| matches!(terminator.kind, TerminatorKind::Conditional { .. }))
            .count(),
        0
    );
    // An empty break edge can be coalesced, but entry must still reach Return
    // without inventing a condition or forming a cycle.
    let mut target = stop.entry_block().expect("stop has an entry block");
    for _ in 0..stop.blocks.len() {
        match &stop
            .block(target)
            .and_then(|block| block.terminator.as_ref())
            .expect("reachable stop block has a terminator")
            .kind
        {
            TerminatorKind::Return { .. } => return,
            TerminatorKind::Branch(edge) => target = edge.target,
            other => panic!("unexpected terminator before stop returns: {other:?}"),
        }
    }
    panic!("bare loop break must reach the following function return");
}

#[test]
fn bare_loop_all_break_exits_may_consume_the_outer_owner() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         fun sink(own input: String): Unit {}\n\
         fun consume(own text: String): Unit {\n\
             loop {\n\
                 val done = sink(text)\n\
                 break\n\
             }\n\
         }",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): Unit { val done = p.consume(\"owned\") }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    assert!(owned.ownership().drops().iter().any(|fact| {
        matches!(fact.point(), UnitDropPoint::LoopExit(_))
            && matches!(fact.target(), UnitDropTarget::Named(_))
            && sources
                .slice(fact.value_origin())
                .is_ok_and(|name| name == "text")
    }));

    let (program, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration(&names, "q", "entry"),
    )
    .expect("coarse LoopExit fact is skipped when every real exit consumed the owner");
    let consume = program.modules[0]
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.consume.d"))
        .expect("consume function exists");
    assert_eq!(
        consume
            .instructions
            .iter()
            .filter(|instruction| matches!(instruction.operation, Operation::Drop { .. }))
            .count(),
        0,
        "consume transfers text to sink and must not synthesize a stale LoopExit drop"
    );
}

#[test]
fn nested_continue_targets_the_inner_while_header() {
    let mut sources = SourceMap::new();
    let (source, parsed) = parsed(
        &mut sources,
        "p/main.ko",
        "package p\n\
         fun nested(own outer: Boolean, own inner: Boolean): Unit {\n\
             while (outer) {\n\
                 while (inner) {\n\
                     if (inner) { continue } else { break }\n\
                 }\n\
                 break\n\
             }\n\
         }\n\
         fun entry(): Unit { val done = nested(false, false) }",
    );
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &parsed)];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);

    let (program, _) = crate::ssa::with_per_family_lowering(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &type_environment,
            &typed,
            &owned,
            declaration(&names, "p", "entry"),
        )
    })
    .expect("nested loop jumps target the nearest context");
    let nested = program.modules[0]
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.nested.d"))
        .expect("nested function exists");
    let entry = nested.entry_block().expect("nested entry exists");
    let outer_header = match &nested
        .block(entry)
        .and_then(|block| block.terminator.as_ref())
        .expect("entry branches to outer header")
        .kind
    {
        TerminatorKind::Branch(edge) => edge.target,
        _ => panic!("nested entry must be a preheader"),
    };
    let conditional_blocks = nested
        .blocks
        .iter()
        .filter(|block| {
            matches!(
                block.terminator.as_ref().map(|terminator| &terminator.kind),
                Some(TerminatorKind::Conditional { .. })
            )
        })
        .map(|block| block.id)
        .collect::<Vec<_>>();
    assert!(conditional_blocks.len() >= 3);
    let inner_targets = nested
        .blocks
        .iter()
        .filter(|block| block.id != entry)
        .filter_map(|block| match &block.terminator.as_ref()?.kind {
            TerminatorKind::Branch(edge)
                if edge.target != outer_header && conditional_blocks.contains(&edge.target) =>
            {
                Some(edge.target)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(inner_targets.iter().any(|target| {
        inner_targets
            .iter()
            .filter(|candidate| *candidate == target)
            .count()
            >= 2
    }));
}

#[test]
fn nested_break_merges_with_the_inner_false_exit_before_outer_return() {
    let mut sources = SourceMap::new();
    let (source, parsed) = parsed(
        &mut sources,
        "p/main.ko",
        "package p\n\
         fun nested(own outer: Boolean, own inner: Boolean): Unit {\n\
             while (outer) {\n\
                 while (inner) { break }\n\
                 return\n\
             }\n\
         }\n\
         fun entry(): Unit { val done = nested(false, false) }",
    );
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &parsed)];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);

    let (program, _) = crate::ssa::with_per_family_lowering(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &type_environment,
            &typed,
            &owned,
            declaration(&names, "p", "entry"),
        )
    })
    .expect("inner break and false exit merge before the outer body continues");
    let nested = program.modules[0]
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.nested.d"))
        .expect("nested function exists");
    let entry = nested.entry_block().expect("nested entry exists");
    let outer_header = match &nested
        .block(entry)
        .and_then(|block| block.terminator.as_ref())
        .expect("entry branches to outer header")
        .kind
    {
        TerminatorKind::Branch(edge) => edge.target,
        _ => panic!("nested entry must be a preheader"),
    };
    let (_, inner_true, inner_false) = nested
        .blocks
        .iter()
        .find_map(|block| match &block.terminator.as_ref()?.kind {
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } if block.id != outer_header => Some((block.id, when_true, when_false)),
            _ => None,
        })
        .expect("inner while header exists");
    let true_merge = match &nested
        .block(inner_true.target)
        .and_then(|block| block.terminator.as_ref())
        .expect("inner break edge exists")
        .kind
    {
        TerminatorKind::Branch(edge) => edge.target,
        _ => panic!("inner break must branch to the inner exit merge"),
    };
    let false_merge = match &nested
        .block(inner_false.target)
        .and_then(|block| block.terminator.as_ref())
        .expect("inner false edge exists")
        .kind
    {
        TerminatorKind::Branch(edge) => edge.target,
        _ => panic!("inner false exit must branch to the inner exit merge"),
    };
    assert_eq!(true_merge, false_merge);
    assert!(matches!(
        nested
            .block(true_merge)
            .and_then(|block| block.terminator.as_ref())
            .map(|terminator| &terminator.kind),
        Some(TerminatorKind::Return { .. })
    ));
}

#[test]
fn while_replaces_outer_list_after_inner_iteration() {
    use super::{
        model::EntityId,
        unit_field_replace_tests::{link_and_run, lower},
        verify::{VerifyErrorKind, verify_program},
    };
    let (mut program, entry) = lower(
        r#"fun entry(): Unit {
    var items = mutableListOf(1)
    var i = 0
    while (i < 3) {
        var next: MutableList<Int> = mutableListOf()
        for (n in items) { next.add(n+1) }
        items = next
        i = i+1
    }
    println("${items[0]}")
}
"#,
        false,
    )
    .expect("the replacement list is independent of the active iteration");
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    link_and_run(&llvm, "", b"4\n");

    // Make the append target the borrowed source instead. The two lists
    // share possible origins across iterations but occupy distinct columns.
    let function = &mut program.modules[0].functions[entry.index()];
    let append = function
        .instructions
        .iter()
        .find(|i| matches!(i.operation, Operation::ContainerAppend { .. }))
        .unwrap();
    let Operation::ContainerAppend { owner, .. } = append.operation else {
        unreachable!()
    };
    let id = append.id;
    let replacement = EntityId::Value(owner);
    let ty = function.entity(replacement).unwrap().ty;
    let sources: Vec<_> = function
        .block(append.block)
        .unwrap()
        .parameters
        .iter()
        .copied()
        .filter(|&arg| arg != replacement && function.entity(arg).unwrap().ty == ty)
        .collect();
    let [EntityId::Value(source)] = sources.as_slice() else {
        panic!("one other list")
    };
    let Operation::ContainerAppend { owner, .. } = &mut function.instructions[id.index()].operation
    else {
        unreachable!()
    };
    *owner = *source;
    let errors = verify_program(&program).expect_err("cannot mutate an active iteration source");
    assert!(
        errors.errors.iter().any(|error| matches!(error.kind,
            VerifyErrorKind::OwnerLoanConflict { value } if value == *source
        )),
        "{errors:?}"
    );
}

#[test]
fn while_returns_after_short_circuit_inout_projection() {
    let run = crate::native_tests::emit_link_and_run(
        "loop_return.ko",
        r#"class Cursor(val tokens: MutableList<String>, var i: Int)
fun at(a: MutableList<String>, i: Int): String = a[i].clone()
fun skip(inout c: Cursor): Unit {
    while (c.i < c.tokens.size) {
        if (c.i > 0 && at(c.tokens,c.i-1) == ";") return
        val k = at(c.tokens,c.i)
        if (k == "var" || k == "for") return
        c.i = c.i+1
    }
}
fun main(): Unit {
    var c = Cursor(mutableListOf("hi",";","x"),0)
    skip(&c)
    println("${c.i}")
}
"#,
        "main",
    );
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"2\n");
}
