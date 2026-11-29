use crate::{
    native_tests::boxed_enum_tests::unit_source::UnitSource,
    ssa::model::{Operation, Origin as SsaOrigin},
};
use lang_frontend::name_resolution::SymbolKind;

const SOURCE: &str = r#"fun read(xs: List<Int>) {}
fun run(flags: List<Int>) {
            var f: move () -> Unit = move {}
            for (_ in flags) { val xs = listOf(1)
                val g: move () -> Unit = move { read(xs) }
                block { f = move { g() } } }
            val used = f()
        }"#;
#[test]
fn exact_default_nested_owned_native_keeps_the_physical_root_slot() {
    let executable = SOURCE.replacen(
        "fun read(xs: List<Int>) {}",
        r#"fun read(xs: List<Int>) { if (xs[0] == 1) { println("read") } }"#,
        1,
    ) + "\nfun entry(): Unit { println(\"zero\"); run(listOf<Int>()); println(\"one\"); run(listOf(1)); println(\"three\"); run(listOf(1, 2, 3)) }";
    for rooted in [false, true] {
        let analyze = |source: &str| {
            if rooted {
                UnitSource::analyze_rooted("nested-owned-carrier-native.ko", source)
            } else {
                UnitSource::analyze("nested-owned-carrier-native.ko", source)
            }
        };
        let unit = analyze(&executable).unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("entry", SymbolKind::Function))
            .unwrap_or_else(|e| {
                panic!(
                    "{rooted}: {e:?} at {:?}",
                    e.span.map(|s| unit.sources().slice(s))
                )
            });
        crate::ssa::verify::verify_program(&program).unwrap();
        let compiled = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let module = program.module(entry.module()).unwrap();
        let f = module
            .function(entry)
            .unwrap()
            .instructions
            .iter()
            .find_map(|i| match i.operation {
                Operation::DirectCall { callee, .. } => module.function(callee),
                _ => None,
            })
            .unwrap();
        assert_original_root_carrier(&unit, module, f);

        let near = executable.replace("val used = f()", "val used = f()\nval again = f()");
        let negative =
            analyze(&near).expect("an extra read-only call is valid, but outside the exact role");
        assert!(
            negative
                .lower_entry(negative.declaration("entry", SymbolKind::Function))
                .is_err()
        );
        run_counted_selected_generations(&compiled);
    }
}

#[test]
fn exact_original_nested_phi_capture_retires_through_the_terminal_root_slot() {
    assert_eq!(SOURCE.len(), 290);
    for unit in [
        UnitSource::analyze("nested-owned-carrier.ko", SOURCE),
        UnitSource::analyze_rooted("nested-owned-carrier.ko", SOURCE),
    ] {
        let unit = unit.unwrap();
        unit.assert_frontend_clean();
        let (program, run) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("ordinary lowering of the unmodified original");
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module(run.module()).unwrap();
        assert_original_root_carrier(&unit, module, module.function(run).unwrap());
    }
}

fn assert_original_root_carrier(
    unit: &UnitSource,
    module: &crate::ssa::model::Module,
    f: &crate::ssa::model::Function,
) {
    use crate::ssa::model::{
        ClosureCaptureMode, ClosureCaptureType, EntityType, Ownership, SsaTypeKind,
    };
    let value_type = |id: crate::ssa::model::ValueId| {
        let EntityType::Value(ty) = f.values[id.index()].ty else {
            panic!("value type");
        };
        ty
    };
    let only_owned_slot = |closure, child| {
        let Some(SsaTypeKind::ConcreteClosure {
            environment,
            captures,
            ..
        }) = module.type_kind(closure)
        else {
            panic!("owning root or nested concrete layout");
        };
        assert_eq!(
            captures,
            &[ClosureCaptureType {
                mode: ClosureCaptureMode::Owned,
                ty: child
            }]
        );
        assert!(matches!(module.type_kind(*environment),
            Some(SsaTypeKind::Aggregate { fields, .. }) if fields == &[child]));
        assert_eq!(module.type_ownership(child), Some(Ownership::MoveOnly));
    };
    let forms: Vec<_> = f
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::ClosureConstruct { .. }))
        .collect();
    let [first_g, first_f, next_g, next_f] = forms.as_slice() else {
        panic!("two real role emissions");
    };
    let value = |i: &crate::ssa::model::Instruction| {
        let [crate::ssa::model::EntityId::Value(value)] = i.results.as_slice() else {
            panic!("real owning value");
        };
        *value
    };
    for (g, outer) in [(*first_g, *first_f), (*next_g, *next_f)] {
        let Operation::ClosureConstruct { captures, .. } = &outer.operation else {
            unreachable!();
        };
        assert_eq!(
            captures,
            &[crate::ssa::model::ClosureCaptureOperand::Owned(value(g))]
        );
        let Operation::ClosureConstruct { captures, .. } = &g.operation else {
            unreachable!();
        };
        let [crate::ssa::model::ClosureCaptureOperand::Owned(xs)] = captures.as_slice() else {
            panic!("actual owned nested List");
        };
        only_owned_slot(value_type(value(outer)), value_type(value(g)));
        only_owned_slot(value_type(value(g)), value_type(*xs));
        assert!(matches!(
            module.type_kind(value_type(*xs)),
            Some(SsaTypeKind::SequentialContainer {
                kind: crate::ssa::model::SequentialContainerKind::List,
                ..
            })
        ));
        for (form, syntax) in [(g, "move { read(xs) }"), (outer, "move { g() }")] {
            assert!(
                matches!(form.origin, SsaOrigin::Source(span) if unit.sources().slice(span) == Ok(syntax))
            );
        }
        let ctor = f
            .instructions
            .iter()
            .find(|i| {
                matches!(i.operation, Operation::ContainerConstruct { .. }) && value(i) == *xs
            })
            .unwrap();
        assert!(ctor.id.index() < g.id.index() && g.id.index() < outer.id.index());
        assert!(!f.instructions.iter().any(|i| matches!(i.operation, Operation::Drop { owner } if owner == value(g) || owner == *xs)));
    }
    use crate::ssa::model::{EntityId, TerminatorKind};
    let outgoing = |form: &crate::ssa::model::Instruction| {
        let TerminatorKind::Branch(edge) = &f
            .block(form.block)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind
        else {
            panic!("formation's real carrying edge");
        };
        edge
    };
    let (first, back) = (outgoing(first_f), outgoing(next_f));
    assert_eq!(first.target, back.target);
    assert_eq!(value_type(value(first_f)), value_type(value(next_f)));
    assert_eq!(value_type(value(first_g)), value_type(value(next_g)));
    let incoming: Vec<_> = f
        .blocks
        .iter()
        .flat_map(|block| match &block.terminator.as_ref().unwrap().kind {
            TerminatorKind::Branch(edge) => [Some(edge), None],
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } => [Some(when_true), Some(when_false)],
            _ => [None, None],
        })
        .flatten()
        .filter(|edge| edge.target == first.target)
        .collect();
    assert_eq!(incoming.len(), 2);
    assert!(incoming.contains(&first) && incoming.contains(&back));
    let header = f.block(first.target).unwrap();
    let index = first
        .arguments
        .iter()
        .position(|arg| *arg == EntityId::Value(value(first_f)))
        .unwrap();
    assert_eq!(back.arguments[index], EntityId::Value(value(next_f)));
    let carried = header.parameters[index];
    assert!(
        first
            .arguments
            .iter()
            .all(|arg| *arg != EntityId::Value(value(first_g)))
    );
    assert!(
        back.arguments
            .iter()
            .all(|arg| *arg != EntityId::Value(value(next_g)))
    );
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &header.terminator.as_ref().unwrap().kind
    else {
        panic!("real steady provider condition");
    };
    assert_eq!(when_true.target, next_f.block);
    let forwarded = |edge: &crate::ssa::model::Edge, entity| {
        edge.arguments
            .iter()
            .position(|arg| *arg == entity)
            .map_or(entity, |i| f.block(edge.target).unwrap().parameters[i])
    };
    let prior = forwarded(when_true, carried);
    let next_body = f.block(next_f.block).unwrap();
    let prior_drop = next_body
        .instructions
        .iter()
        .find_map(|id| {
            let i = f.instruction(*id).unwrap();
            matches!(i.operation, Operation::Drop { owner } if EntityId::Value(owner) == prior)
                .then_some(i)
        })
        .unwrap();
    assert!(next_f.id.index() < prior_drop.id.index());
    let terminal = forwarded(when_false, carried);
    let terminals: Vec<_> = f.instructions.iter().filter(|i| matches!((&i.operation, &i.origin),
        (Operation::CallableInvoke { .. }, SsaOrigin::Source(span)) if unit.sources().slice(*span) == Ok("f()"))).collect();
    let [zero, full] = terminals.as_slice() else {
        panic!("separate original calls");
    };
    let called = |i: &crate::ssa::model::Instruction| {
        let Operation::CallableInvoke { callable, .. } = i.operation else {
            unreachable!();
        };
        EntityId::Value(callable)
    };
    assert_eq!(full.block, when_false.target);
    assert_eq!(called(full), terminal);
    let thin = f
        .instructions
        .iter()
        .find(|i| matches!(i.operation, Operation::FunctionAddress { .. }))
        .unwrap();
    let from_thin = |actual| {
        let mut todo = vec![actual];
        let mut visited = std::collections::BTreeSet::new();
        let mut proved = false;
        while let Some(entity) = todo.pop() {
            if entity == EntityId::Value(value(thin)) {
                proved = true;
                continue;
            }
            if !visited.insert(entity) {
                return false;
            }
            let Some((target, ordinal)) = f.blocks.iter().find_map(|b| {
                b.parameters
                    .iter()
                    .position(|parameter| *parameter == entity)
                    .map(|index| (b.id, index))
            }) else {
                return false;
            };
            let mut edges = f
                .blocks
                .iter()
                .flat_map(|b| match &b.terminator.as_ref().unwrap().kind {
                    TerminatorKind::Branch(edge) => [Some(edge), None],
                    TerminatorKind::Conditional {
                        when_true,
                        when_false,
                        ..
                    } => [Some(when_true), Some(when_false)],
                    _ => [None, None],
                })
                .flatten()
                .filter(|edge| edge.target == target)
                .peekable();
            if edges.peek().is_none() {
                return false;
            }
            todo.extend(edges.map(|edge| edge.arguments[ordinal]));
        }
        proved
    };
    assert!(from_thin(called(zero)));
    assert_ne!(called(zero), called(full));
    let (guard_block, zero_edge) = f
        .blocks
        .iter()
        .find_map(|block| {
            let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &block.terminator.as_ref()?.kind
            else {
                return None;
            };
            (when_true.target == first_f.block).then_some((block.id, when_false))
        })
        .expect("original provider's first guard");
    assert_ne!(guard_block, header.id);
    assert_ne!(zero_edge.target, first.target);
    let mut pending = vec![zero_edge.target];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(block) = pending.pop() {
        if !seen.insert(block) {
            continue;
        }
        assert_ne!(block, first_f.block);
        assert_ne!(block, header.id);
        assert_ne!(block, full.block);
        match &f.block(block).unwrap().terminator.as_ref().unwrap().kind {
            TerminatorKind::Branch(e) => pending.push(e.target),
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } => {
                pending.extend([when_true.target, when_false.target]);
            }
            _ => {}
        }
    }
    assert!(seen.contains(&zero.block));
    assert!(f.instructions.iter().any(|i| i.block == first_f.block
        && i.id.index() > first_f.id.index()
        && matches!(i.operation, Operation::Drop { owner } if from_thin(EntityId::Value(owner)))));
    for terminal in terminals {
        let drops = f.instructions.iter().filter(|i|
            matches!(i.operation, Operation::Drop { owner } if EntityId::Value(owner) == called(terminal))
        ).collect::<Vec<_>>();
        let [drop] = drops.as_slice() else {
            panic!("one destructor for this terminal root");
        };
        assert_eq!(drop.block, terminal.block);
        assert!(drop.id.index() > terminal.id.index());
    }
}

fn run_counted_selected_generations(ir: &str) {
    use crate::native_tests::{TestDirectory, boxed_enum_tests::assert_success};
    let directory = TestDirectory::create();
    let input = directory.join("nested-owned-carrier.ll");
    let counter = directory.join("nested-owned-carrier-counter.c");
    let output = directory.join("nested-owned-carrier");
    assert!(ir.contains("@malloc(") && ir.contains("@free(") && ir.contains("@write("));
    std::fs::write(
        &input,
        ir.replace("@malloc(", "@counted_malloc(")
            .replace("@free(", "@counted_free(")
            .replace("@write(", "@counted_write("),
    )
    .unwrap();
    // The provider has three source roles, but the empty flags use no buffer.
    // Every tracked identity is assigned anew, even when malloc reuses an address.
    std::fs::write(
        &counter,
        br#"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <string.h>
static void *live[32];
static size_t sizes[32];
static int allocations, releases, reads, phases;
static const int expected_order[] = {1, 0, 3, 4, 5, 2};
static const size_t expected_sizes[] = {4, 4, 12, 4, 4, 4};
// Origin by harness phase and independently checked List<Int> buffer size:
// [flags(1), xs(1), flags(3), xs(3#1), xs(3#2), xs(3#3)].
void *counted_malloc(size_t size) {
    assert(allocations < 6);
    assert(size == expected_sizes[allocations]);
    assert(phases == (allocations < 2 ? 2 : 3));
    void *p = malloc(size);
    assert(p);
    for (int i = 0; i < allocations; ++i) assert(live[i] != p);
    live[allocations] = p;
    sizes[allocations++] = size;
    return p;
}
void counted_free(void *p) {
    assert(p);
    for (int i = 0; i < allocations; ++i) {
        if (live[i] != p) continue;
        assert(releases < 6 && expected_order[releases] == i);
        if (i == 3) assert(allocations == 5 && live[4] && reads == 1);
        if (i == 4) assert(allocations == 6 && live[5] && reads == 1);
        if (i == 1) assert(reads == 1);
        if (i == 5) assert(reads == 2);
        ++releases;
        live[i] = NULL;
        free(p);
        return;
    }
    fprintf(stderr, "untracked or duplicate free: %p\n", p);
    abort();
}
ssize_t counted_write(int fd, const void *bytes, size_t size) {
    if (fd == STDOUT_FILENO && size == 4 && !memcmp(bytes, "zero", size)) {
        assert(phases++ == 0 && allocations == 0 && releases == 0 && reads == 0);
    }
    if (fd == STDOUT_FILENO && size == 3 && !memcmp(bytes, "one", size)) {
        assert(phases++ == 1 && allocations == 0 && releases == 0 && reads == 0);
    }
    if (fd == STDOUT_FILENO && size == 5 && !memcmp(bytes, "three", size)) {
        assert(phases++ == 2 && allocations == 2 && releases == 2 && reads == 1);
    }
    if (fd == STDOUT_FILENO && size == 4 && !memcmp(bytes, "read", size)) {
        assert(reads == 0
            ? phases == 2 && allocations == 2 && releases == 0 && live[0] && live[1]
            : reads == 1 && phases == 3 && allocations == 6 && releases == 4 &&
              !live[0] && !live[1] && live[2] && !live[3] && !live[4] && live[5]);
        ++reads;
    }
    return write(fd, bytes, size);
}
__attribute__((destructor)) static void verify_events(void) {
    assert(allocations == 6 && releases == 6 && reads == 2 && phases == 3);
    for (int i = 0; i < allocations; ++i) assert(!live[i]);
}
"#,
    )
    .unwrap();
    let linked = std::process::Command::new(crate::test_support::ir_clang())
        .arg(input)
        .arg(counter)
        .arg("-o")
        .arg(&output)
        .output()
        .unwrap();
    assert!(linked.status.success(), "{linked:?}");
    let run = std::process::Command::new(output).output().unwrap();
    assert_success(&run, b"zero\none\nread\nthree\nread\n");
}

#[test]
fn exact_marker_owned_slot_one_lowers_actual_loop_and_recursive_destructor() {
    use crate::ssa::model::{
        ClosureCaptureOperand::Owned, Edge, EntityId, Ownership, ScalarConstant, SsaTypeKind,
        TerminatorKind,
    };
    const SOURCE: &str = r#"fun read(xs: List<Int>) {}
fun run(flags: List<Int>) {
            var f: move () -> Unit = move {}
            for (_ in flags) {
                val marker = 1
                val xs = listOf(1)
                val g: move () -> Unit = move { read(xs) }
                f = move { val keep = marker
val ignored = g() }
            }
            val used = f()
        }"#;
    for rooted in [false, true] {
        let analyze = |src| {
            if rooted {
                UnitSource::analyze_rooted("owned-slot-one.ko", src)
            } else {
                UnitSource::analyze("owned-slot-one.ko", src)
            }
        };
        let unit = analyze(SOURCE).unwrap();
        unit.assert_frontend_clean();
        let (program, id) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap_or_else(|error| {
                panic!(
                    "{rooted}: {error:?} at {:?}",
                    error.span.map(|span| unit.sources().slice(span))
                )
            });
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module(id.module()).unwrap();
        let run = module.function(id).unwrap();
        let marker_start = SOURCE.find("val marker = 1").unwrap() + "val marker = ".len();
        let formations = run
            .instructions
            .iter()
            .filter(|op| matches!(op.operation, Operation::ClosureConstruct { .. }))
            .collect::<Vec<_>>();
        let [first_g, first_f, next_g, next_f] = formations.as_slice() else {
            panic!("two phases of each real layout");
        };
        let value = |op: &crate::ssa::model::Instruction| {
            let [EntityId::Value(v)] = op.results.as_slice() else {
                panic!("actual owning Value");
            };
            *v
        };
        let value_type =
            |value: crate::ssa::model::ValueId| run.values[value.index()].ty.semantic_type();
        let mut callable = None;
        let mut roots = std::collections::BTreeSet::new();
        for (g, f) in [(*first_g, *first_f), (*next_g, *next_f)] {
            let Operation::ClosureConstruct {
                closure,
                thunk,
                captures,
            } = &f.operation
            else {
                unreachable!()
            };
            let [Owned(marker), Owned(child)] = captures.as_slice() else {
                panic!("exact marker/g fields");
            };
            assert_eq!(*child, value(g));
            let Some(SsaTypeKind::ConcreteClosure {
                environment,
                captures: fields,
                ..
            }) = module.type_kind(*closure)
            else {
                panic!("actual root layout");
            };
            let [copy_field, owned_field] = fields.as_slice() else {
                panic!("physical two-field environment");
            };
            let marker_type = value_type(*marker);
            assert_eq!(
                [copy_field.ty, owned_field.ty],
                [marker_type, value_type(*child)]
            );
            assert_eq!(
                module.aggregate_fields(*environment),
                Some([marker_type, value_type(*child)].as_slice())
            );
            assert_eq!(
                module.type_ownership(marker_type),
                Some(Ownership::Copyable)
            );
            let definition = run
                .instructions
                .iter()
                .find(|op| op.results == [EntityId::Value(*marker)])
                .unwrap();
            assert_eq!(definition.origin.span().start(), marker_start);
            assert!(matches!(
                definition.operation,
                Operation::Constant(ScalarConstant::Integer(1))
            ));
            let Operation::ClosureConstruct { captures, .. } = &g.operation else {
                unreachable!()
            };
            let [Owned(list)] = captures.as_slice() else {
                panic!("actual owning List");
            };
            assert!(roots.insert(*list));
            assert!(
                run.instructions
                    .iter()
                    .any(|op| op.results == [EntityId::Value(*list)]
                        && matches!(op.operation, Operation::ContainerConstruct { .. }))
            );
            assert!(!run.instructions.iter().any(|op|matches!(op.operation,Operation::Drop{owner}if [*marker,*child,*list].contains(&owner))));
            let actual = (
                *closure,
                *thunk,
                marker_type,
                value_type(*child),
                value_type(*list),
            );
            assert!(
                callable
                    .replace(actual)
                    .is_none_or(|former| former == actual)
            );
        }
        let forward = |edge: &Edge, entity| {
            let index = edge
                .arguments
                .iter()
                .position(|input| *input == entity)
                .expect("physical owner is an actual edge parameter");
            run.block(edge.target).unwrap().parameters[index]
        };
        let edge = |form: &crate::ssa::model::Instruction| {
            let TerminatorKind::Branch(edge) = &run
                .block(form.block)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind
            else {
                panic!("actual loop carry");
            };
            edge
        };
        let (first, back) = (edge(first_f), edge(next_f));
        assert_eq!(first.target, back.target);
        let live = forward(first, EntityId::Value(value(first_f)));
        assert_eq!(forward(back, EntityId::Value(value(next_f))), live);
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &run
            .block(first.target)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind
        else {
            panic!("actual steady provider guard");
        };
        let prior = forward(when_true, live);
        let terminal = forward(when_false, live);
        let prior_drop = run
            .instructions
            .iter()
            .find(|op| {
                op.block == next_f.block
                    && matches!(op.operation,Operation::Drop{owner}if EntityId::Value(owner)==prior)
            })
            .unwrap();
        assert!(prior_drop.id.index() > next_f.id.index());
        let ops = run
            .block(when_false.target)
            .unwrap()
            .instructions
            .iter()
            .map(|id| run.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        let (terminal_unit, effects) = ops.split_last().expect("terminal lexical Unit");
        assert_eq!(
            terminal_unit.operation,
            Operation::Constant(ScalarConstant::Unit),
        );
        assert_eq!(
            unit.sources().slice(terminal_unit.origin.span()),
            Ok("val used = f()"),
        );
        let [end, invoke, retire] = effects else {
            panic!("provider retirement then actual f call/drop: {effects:?}");
        };
        assert!(matches!(end.operation, Operation::BorrowEnd { .. }));
        assert!(
            matches!(invoke.operation,Operation::CallableInvoke{callable,..}if EntityId::Value(callable)==terminal)
        );
        assert_eq!(unit.sources().slice(invoke.origin.span()), Ok("f()"));
        assert!(
            matches!(retire.operation,Operation::Drop{owner}if EntityId::Value(owner)==terminal)
        );

        let (layout, thunk, marker, child, list) = callable.unwrap();
        let thunk = module.function(thunk).unwrap();
        let [EntityId::Loan(env)] = thunk.blocks[0].parameters.as_slice() else {
            panic!("readonly actual outer environment");
        };
        let nested = thunk
            .instructions
            .iter()
            .find_map(|op| match (&op.operation, op.results.as_slice()) {
                (Operation::SharedFieldLoan { base, field: 1 }, [EntityId::Loan(field)])
                    if base == env =>
                {
                    Some(*field)
                }
                _ => None,
            })
            .expect("actual field1 loan, not marker");
        let viewed = thunk
            .instructions
            .iter()
            .find_map(|op| match (&op.operation, op.results.as_slice()) {
                (Operation::CallableViewOf { source }, [EntityId::Loan(view)])
                    if *source == nested =>
                {
                    Some(*view)
                }
                _ => None,
            })
            .expect("actual CallableView from field1");
        assert!(thunk.instructions.iter().any(
            |op| matches!(op.operation,Operation::CallableInvokeView{view,..}if view==viewed)
                && unit.sources().slice(op.origin.span()) == Ok("g()")
        ));
        let llvm = crate::llvm::render_verified_program(&program).unwrap();
        let glue = |ty: crate::ssa::model::SsaTypeId| {
            let name = format!("@koven.drop.t{}(", ty.index());
            llvm.lines()
                .skip_while(|l| !(l.starts_with("define ") && l.contains(&name)))
                .skip(1)
                .take_while(|line| *line != "}")
                .collect::<Vec<_>>()
        };
        let f_drop = glue(layout);
        let g_drop = glue(child);
        let recursive = |body: &[&str], ty: crate::ssa::model::SsaTypeId, index| {
            assert_eq!(
                body.iter()
                    .filter(|l| l.contains("call ")
                        && l.contains(&format!("@koven.drop.t{}(", ty.index()))
                        && l.contains(&format!("%capture{index}")))
                    .count(),
                1
            );
        };
        recursive(&f_drop, child, 1);
        recursive(&g_drop, list, 0);
        assert!(f_drop.iter().all(|l| !l.contains("%capture0")
            && !l.contains(&format!("@koven.drop.t{}(", marker.index()))));
        assert_eq!(
            glue(list)
                .iter()
                .filter(|l| l.contains("call void @free("))
                .count(),
            1
        );
        let near = SOURCE.replace("val used = f()", "val used = f()\nval again = f()");
        let wrong = analyze(&near).unwrap();
        wrong.assert_frontend_clean();
        assert!(
            wrong
                .lower_entry(wrong.declaration("run", SymbolKind::Function))
                .is_err()
        );
    }
}

#[test]
fn exact_lawful_nested_owned_continue_transports_the_fresh_root() {
    const TEXT: &str = "fun read(xs: List<Int>) {}\nfun run(flags: List<Boolean>) {\nvar f: move () -> Unit = move {}\nfor (_ in flags) { val xs = listOf(1)\nval g: move () -> Unit = move { read(xs) }\nf = move { g() }\ncontinue }\nval used = f() }";
    for unit in [
        UnitSource::analyze("nested-owned-continue.ko", TEXT),
        UnitSource::analyze_rooted("nested-owned-continue.ko", TEXT),
    ] {
        let unit = unit.unwrap();
        unit.assert_frontend_clean();
        let (program, run) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("ordinary qualified Continue");
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module(run.module()).unwrap();
        let function = module.function(run).unwrap();
        assert_original_root_carrier(&unit, module, function);
        assert_eq!(
            function
                .blocks
                .iter()
                .filter(|block| block
                    .terminator
                    .as_ref()
                    .is_some_and(|term| unit.sources().slice(term.origin.span()) == Ok("continue")))
                .count(),
            2
        );
    }
}

#[test]
fn exact_lawful_nested_owned_break_transports_only_the_taken_root() {
    use crate::ssa::model::{ClosureCaptureOperand, EntityId, TerminatorKind};
    const TEXT: &str = "fun read(xs: List<Int>) {}\nfun run(flags: List<Boolean>) {\nvar f: move () -> Unit = move {}\nfor (_ in flags) { val xs = listOf(1)\nval g: move () -> Unit = move { read(xs) }\nf = move { g() }\nbreak }\nval used = f() }";
    for unit in [
        UnitSource::analyze("nested-owned-break.ko", TEXT),
        UnitSource::analyze_rooted("nested-owned-break.ko", TEXT),
    ] {
        let unit = unit.unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("ordinary qualified Break");
        crate::ssa::verify::verify_program(&program).unwrap();
        let run = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let one = |op: &crate::ssa::model::Instruction| {
            let [EntityId::Value(value)] = op.results.as_slice() else {
                panic!("one owner")
            };
            *value
        };
        let captures = run
            .instructions
            .iter()
            .filter_map(|op| {
                if let Operation::ClosureConstruct { captures, .. } = &op.operation {
                    let [ClosureCaptureOperand::Owned(child)] = captures.as_slice() else {
                        panic!("one owned field")
                    };
                    Some((op, *child))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let [(g, xs), (f, child)] = captures.as_slice() else {
            panic!("no steady formation on Break")
        };
        assert_eq!(one(g), *child);
        assert!(run.instructions.iter().all(|op| !matches!(op.operation, Operation::Drop { owner } if owner == *xs || owner == *child)));
        let thin = run
            .instructions
            .iter()
            .find(|op| matches!(op.operation, Operation::FunctionAddress { .. }))
            .unwrap();
        let provider = &TEXT[TEXT.find("for (_").unwrap()..TEXT.find("\nval used = f()").unwrap()];
        let conditional = run
            .blocks
            .iter()
            .filter_map(|block| {
                let term = block.terminator.as_ref()?;
                let TerminatorKind::Conditional {
                    condition,
                    when_true,
                    when_false,
                } = &term.kind
                else {
                    return None;
                };
                Some((block.id, term, *condition, when_true, when_false))
            })
            .collect::<Vec<_>>();
        let [(gate, guard_term, condition, entered, zero)] = conditional.as_slice() else {
            panic!("one initial gate; no steady guard");
        };
        assert_eq!(unit.sources().slice(guard_term.origin.span()), Ok(provider));
        let def = |entity| {
            run.instructions
                .iter()
                .find(|op| op.results.as_slice() == [entity])
                .unwrap()
        };
        let Operation::Compare { .. } = def(EntityId::Value(*condition)).operation else {
            panic!("actual provider condition");
        };
        let lengths = run
            .instructions
            .iter()
            .filter_map(|op| {
                if let Operation::ContainerLength { owner } = op.operation {
                    Some(owner)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let [provider_loan] = lengths.as_slice() else {
            panic!("one real provider");
        };
        let element_places = run
            .instructions
            .iter()
            .filter_map(|op| {
                let Operation::ContainerElementPlace { owner, .. } = op.operation else {
                    return None;
                };
                let [EntityId::Place(place)] = op.results.as_slice() else {
                    panic!("real element place");
                };
                Some((owner, *place))
            })
            .collect::<Vec<_>>();
        let [(element_provider, place)] = element_places.as_slice() else {
            panic!("one accessed element");
        };
        let element_loan = run
            .instructions
            .iter()
            .find_map(|op| {
                let Operation::BorrowBegin {
                    place: loan_place, ..
                } = op.operation
                else {
                    return None;
                };
                if loan_place != *place {
                    return None;
                }
                let [EntityId::Loan(loan)] = op.results.as_slice() else {
                    panic!("real element loan");
                };
                Some(*loan)
            })
            .unwrap();

        // Respect CFG folding: only the dynamic path, qualified gate and
        // edge argument mapping matter, not where a successor's operations land.
        let trace = |first: &crate::ssa::model::Edge| {
            use std::collections::{BTreeMap, BTreeSet};
            let mut seen = BTreeSet::from([*gate]);
            let mut incoming = first;
            let mut owners = BTreeMap::new();
            let mut timeline = Vec::new();
            let resolved =
                |owners: &BTreeMap<_, _>, entity| owners.get(&entity).copied().unwrap_or(entity);
            loop {
                assert!(
                    seen.insert(incoming.target),
                    "no backedge/steady cycle on either Break lane"
                );
                let block = run.block(incoming.target).unwrap();
                let next: Vec<_> = block
                    .parameters
                    .iter()
                    .copied()
                    .zip(incoming.arguments.iter().map(|arg| resolved(&owners, *arg)))
                    .collect();
                owners.extend(next);
                for id in &block.instructions {
                    let op = run.instruction(*id).unwrap();
                    let instant = match op.operation {
                        Operation::Drop { owner } => {
                            Some(("drop", resolved(&owners, EntityId::Value(owner))))
                        }
                        Operation::BorrowEnd { loan } => {
                            Some(("end", resolved(&owners, EntityId::Loan(loan))))
                        }
                        Operation::CallableInvoke { callable, .. } => {
                            assert_eq!(unit.sources().slice(op.origin.span()), Ok("f()"));
                            Some(("call", resolved(&owners, EntityId::Value(callable))))
                        }
                        Operation::ClosureConstruct { .. } => {
                            Some(("form", EntityId::Value(one(op))))
                        }
                        _ => None,
                    };
                    if let Some(instant) = instant {
                        timeline.push(instant);
                    }
                }
                match &block.terminator.as_ref().unwrap().kind {
                    TerminatorKind::Branch(edge) => incoming = edge,
                    TerminatorKind::Return { values } if values.is_empty() => break,
                    other => panic!("a Break lane cannot contain a second dispatch: {other:?}"),
                }
            }
            (timeline, owners)
        };
        let (taken, taken_origins) = trace(entered);
        let (zero, _) = trace(zero);
        let provider = *provider_loan;
        assert_eq!(
            taken_origins
                .get(element_provider)
                .copied()
                .unwrap_or(*element_provider),
            provider
        );
        let thin = EntityId::Value(one(thin));
        let fresh = EntityId::Value(one(f));
        assert_eq!(zero, [("end", provider), ("call", thin), ("drop", thin)]);
        assert_eq!(
            taken,
            [
                ("form", EntityId::Value(one(g))),
                ("form", fresh),
                ("drop", thin),
                ("end", EntityId::Loan(element_loan)),
                ("end", provider),
                ("call", fresh),
                ("drop", fresh),
            ]
        );
    }
}

#[test]
fn exact_lawful_nested_owned_boolean_fallthrough_transports_the_fresh_root() {
    const TEXT: &str = "fun read(xs: List<Int>) {}\nfun run(flags: List<Boolean>) {\nvar f: move () -> Unit = move {}\nfor (_ in flags) { val xs = listOf(1)\nval g: move () -> Unit = move { read(xs) }\nf = move { g() }\n }\nval used = f() }";
    for unit in [
        UnitSource::analyze("nested-owned-fallthrough.ko", TEXT),
        UnitSource::analyze_rooted("nested-owned-fallthrough.ko", TEXT),
    ] {
        let unit = unit.unwrap();
        unit.assert_frontend_clean();
        let (program, run) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("ordinary legal Boolean fallthrough");
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module(run.module()).unwrap();
        assert_original_root_carrier(&unit, module, module.function(run).unwrap());
    }
}
