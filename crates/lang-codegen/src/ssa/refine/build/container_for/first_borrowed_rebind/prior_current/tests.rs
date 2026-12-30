use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
use lang_frontend::name_resolution::SymbolKind;

const SOURCE: &str = r#"fun read(xs: List<Int>) {}
fun run(flags: List<Boolean>) {
            var f: move () -> Unit = move {}
            var g: move () -> Unit = move {}
            for (_ in flags) {
                val prior = f
                val xs = listOf(1)
                block { g = prior }
                block { f = move { read(xs) } }
            }
            val first = g()
            val second = f()
        }"#;

#[test]
fn exact_default_prior_current_has_three_verified_exhaustion_roles() {
    let source = SOURCE;
    let native = source.replacen(
        "fun read(xs: List<Int>) {}",
        r#"fun read(xs: List<Int>) { if (xs[0] == 1) { println("read") } }"#,
        1,
    ) + r#"
fun entry(): Unit {
    println("zero"); run(listOf<Boolean>())
    println("one"); run(listOf(true))
    println("three"); run(listOf(true,false,true))
}
"#;
    for rooted in [false, true] {
        for (text, native) in [(source, false), (native.as_str(), true)] {
            let unit = if rooted {
                UnitSource::analyze_rooted("prior-current.ko", text)
            } else {
                UnitSource::analyze("prior-current.ko", text)
            }
            .unwrap();
            unit.assert_frontend_clean();
            let run = unit.declaration("run", SymbolKind::Function);
            let entry = if native {
                unit.declaration("entry", SymbolKind::Function)
            } else {
                run
            };
            let result = unit.lower_entry(entry);
            let (program, entry) = result.unwrap();
            crate::ssa::verify::verify_program(&program).unwrap();
            if native {
                let ir = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
                check_native_roles(&ir);
            } else {
                crate::llvm::render_verified_program(&program).unwrap();
            }
        }
        let near = source.replace("val second = f()", "val second = f()\nval again = f()");
        let unit = if rooted {
            UnitSource::analyze_rooted("prior-current-near.ko", &near)
        } else {
            UnitSource::analyze("prior-current-near.ko", &near)
        }
        .unwrap();
        unit.assert_frontend_clean();
        assert!(
            unit.lower_entry(unit.declaration("run", SymbolKind::Function))
                .is_err()
        );
    }
}

fn check_native_roles(ir: &str) {
    use crate::native_tests::{TestDirectory, boxed_enum_tests::assert_success};
    let dir = TestDirectory::create();
    let input = dir.join("prior-current.ll");
    let counter = dir.join("prior-current.c");
    let output = dir.join("prior-current");
    assert!(ir.contains("@malloc(") && ir.contains("@free(") && ir.contains("@write("));
    std::fs::write(
        &input,
        crate::test_support::hook_writes(
            &ir.replace("@malloc(", "@marked_malloc(")
                .replace("@free(", "@marked_free("),
            "marked_write",
        ),
    )
    .unwrap();
    std::fs::write(
        &counter,
        br#"
#include <assert.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static void *live[6];
static int makes, frees, reads, phase;
static const size_t bytes[] = {1, 4, 3, 4, 4, 4};
static const int order[] = {1, 0, 3, 4, 5, 2};
void *marked_malloc(size_t size) {
    assert(makes < 6 && size == bytes[makes]);
    assert(phase == (makes < 2 ? 2 : 3));
    void *ptr = malloc(size);
    assert(ptr);
    for (int i=0;i<makes;i++) assert(live[i] != ptr);
    live[makes++] = ptr;
    return ptr;
}
void marked_free(void *ptr) {
    assert(frees < 6 && live[order[frees]] == ptr && ptr);
    if (frees == 2) assert(makes == 6 && reads == 1 && live[4] && live[5]);
    if (frees == 3) assert(reads == 2 && live[5]);
    if (frees == 4) assert(reads == 3 && !live[4]);
    live[order[frees++]] = NULL;
    free(ptr);
}
ssize_t marked_write(int fd,const void *data,size_t size) {
    if (fd == STDOUT_FILENO && size == 4 && !memcmp(data,"zero",size))
        assert(phase++ == 0 && makes == 0 && reads == 0 && frees == 0);
    if (fd == STDOUT_FILENO && size == 3 && !memcmp(data,"one",size))
        assert(phase++ == 1 && makes == 0 && reads == 0 && frees == 0);
    if (fd == STDOUT_FILENO && size == 5 && !memcmp(data,"three",size))
        assert(phase++ == 2 && makes == 2 && reads == 1 && frees == 2);
    if (fd == STDOUT_FILENO && size == 4 && !memcmp(data,"read",size)) {
        if (reads == 0) assert(phase == 2 && live[0] && live[1] && frees == 0);
        else if (reads == 1) assert(phase == 3 && frees == 3 && !live[3] && live[4] && live[5]);
        else if (reads == 2) assert(phase == 3 && frees == 4 && !live[4] && live[5]);
        else abort();
        reads++;
    }
    return write(fd,data,size);
}
__attribute__((destructor)) static void check(void) {
    assert(makes == 6 && frees == 6 && reads == 3 && phase == 3);
    for(int i=0;i<6;i++) assert(!live[i]);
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
    assert_success(
        &std::process::Command::new(output).output().unwrap(),
        b"zero\none\nread\nthree\nread\nread\n",
    );
}

#[test]
fn exact_prior_current_ownership_contract_carries_real_owned_slots() {
    for unit in [
        UnitSource::analyze("prior-current-identity.ko", SOURCE),
        UnitSource::analyze_rooted("prior-current-identity.ko", SOURCE),
    ] {
        let unit = unit.unwrap();
        unit.assert_frontend_clean();
        let (program, run) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        assert_roles(&unit, program.module(run.module()).unwrap(), run);
    }
}

fn assert_roles(
    unit: &UnitSource,
    module: &crate::ssa::model::Module,
    id: crate::ssa::model::FunctionId,
) {
    use crate::ssa::model::{
        BlockId, ClosureCaptureMode, ClosureCaptureOperand, Edge, EntityId, Instruction, Operation,
        SsaTypeKind, TerminatorKind,
    };
    let run = module.function(id).unwrap();
    let forms: Vec<_> = run
        .instructions
        .iter()
        .filter(|op| matches!(op.operation, Operation::ClosureConstruct { .. }))
        .collect();
    let [first, second, steady] = forms.as_slice() else {
        panic!("one real construction per peeled phase and one on the steady backedge: {forms:?}");
    };
    let value = |op: &Instruction| {
        let [EntityId::Value(id)] = op.results.as_slice() else {
            panic!("one physical owning result");
        };
        *id
    };
    let ty = |inst: &Instruction| match inst.operation {
        Operation::ClosureConstruct { closure, .. } => closure,
        _ => panic!("true physical closure"),
    };
    let layout = ty(first);
    let mut roots = std::collections::BTreeSet::new();
    for form in [*first, *second, *steady] {
        let Operation::ClosureConstruct {
            closure, captures, ..
        } = &form.operation
        else {
            unreachable!()
        };
        assert_eq!(*closure, layout);
        assert_eq!(
            unit.sources().slice(form.origin.span()),
            Ok("move { read(xs) }")
        );
        let [ClosureCaptureOperand::Owned(xs)] = captures.as_slice() else {
            panic!("owning slot zero only");
        };
        assert!(roots.insert(*xs));
        let list = run
            .instructions
            .iter()
            .find(|op| op.results == [EntityId::Value(*xs)])
            .unwrap();
        assert!(matches!(
            list.operation,
            Operation::ContainerConstruct { .. }
        ));
        assert_eq!(unit.sources().slice(list.origin.span()), Ok("listOf(1)"));
        assert_eq!(list.block, form.block);
        let Some(SsaTypeKind::ConcreteClosure {
            captures,
            environment,
            ..
        }) = module.type_kind(layout)
        else {
            panic!("actual owning environment");
        };
        let [field] = captures.as_slice() else {
            panic!("one typed capture");
        };
        assert_eq!(field.mode, ClosureCaptureMode::Owned);
        assert_eq!(run.values[xs.index()].ty.semantic_type(), field.ty);
        assert!(
            matches!(module.type_kind(*environment),Some(SsaTypeKind::Aggregate{fields,..}) if fields.as_slice()==[field.ty])
        );
    }
    assert!(
        !run.instructions
            .iter()
            .any(|op| matches!(op.operation,Operation::Drop{owner} if roots.contains(&owner)))
    );
    let term = |block| &run.block(block).unwrap().terminator.as_ref().unwrap().kind;
    let next = |block| match term(block) {
        TerminatorKind::Branch(edge) => edge,
        other => panic!("real carrying branch: {other:?}"),
    };
    let split = |block| match term(block) {
        TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } => (when_true, when_false),
        other => panic!("real loop guard: {other:?}"),
    };
    let deliver = |edge: &Edge, id| {
        let target = run.block(edge.target).unwrap();
        let mut matches = edge
            .arguments
            .iter()
            .enumerate()
            .filter(|(_, arg)| **arg == id);
        let value = matches.next().map_or(id, |(i, _)| target.parameters[i]);
        assert!(
            matches.next().is_none(),
            "physical owner occurs at most once on the edge"
        );
        value
    };
    let one_check = next(first.block);
    let (two, one) = split(one_check.target);
    assert_eq!(two.target, second.block);
    let first_to_header = deliver(one_check, EntityId::Value(value(first)));
    let from_first = deliver(two, first_to_header);
    let into = next(second.block);
    let back = next(steady.block);
    assert_eq!(into.target, back.target);
    let first_prior = deliver(into, from_first);
    let first_current = deliver(into, EntityId::Value(value(second)));
    assert_ne!(first_prior, first_current);
    let header = run.block(into.target).unwrap();
    assert!(header.parameters.contains(&first_prior) && header.parameters.contains(&first_current));
    let (more, last) = split(header.id);
    assert_eq!(more.target, steady.block);
    let old_g = deliver(more, first_prior);
    let old_f = deliver(more, first_current);
    assert_eq!(
        deliver(back, old_f),
        first_prior,
        "g gets the actual former f"
    );
    assert_eq!(
        deliver(back, EntityId::Value(value(steady))),
        first_current,
        "fresh f retains its own slot"
    );
    let operations = |block| {
        run.block(block)
            .unwrap()
            .instructions
            .iter()
            .map(|i| run.instruction(*i).unwrap())
            .collect::<Vec<_>>()
    };
    let steady_ops = operations(steady.block);
    let drops = steady_ops
        .iter()
        .filter_map(|op| match op.operation {
            Operation::Drop { owner } => Some(EntityId::Value(owner)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(drops, [old_g]);
    let terminal = |block: BlockId| {
        let ops = operations(block)
            .into_iter()
            .filter(|op| {
                !matches!(
                    op.operation,
                    Operation::Constant(crate::ssa::model::ScalarConstant::Unit)
                )
            })
            .collect::<Vec<_>>();
        let [end, g, gd, f, fd] = ops.as_slice() else {
            panic!("source retirement and two terminal calls/drops: {ops:?}");
        };
        assert!(matches!(end.operation, Operation::BorrowEnd { .. }));
        let called = |op: &Instruction| match op.operation {
            Operation::CallableInvoke { callable, .. } => callable,
            _ => panic!("actual terminal call"),
        };
        assert_eq!(unit.sources().slice(g.origin.span()), Ok("g()"));
        assert_eq!(unit.sources().slice(f.origin.span()), Ok("f()"));
        assert!(matches!(gd.operation,Operation::Drop{owner}if owner==called(g)));
        assert!(matches!(fd.operation,Operation::Drop{owner}if owner==called(f)));
        [EntityId::Value(called(g)), EntityId::Value(called(f))]
    };
    assert_eq!(
        terminal(last.target),
        [deliver(last, first_prior), deliver(last, first_current)]
    );
    let [_, one_f] = terminal(one.target);
    assert_eq!(one_f, deliver(one, first_to_header));

    let zero = run
        .blocks
        .iter()
        .find_map(|block| match term(block.id) {
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } if when_true.target == first.block => Some(when_false),
            _ => None,
        })
        .expect("initial gate has an independent zero arm");
    assert_eq!(
        [
            next(zero.target).target,
            next(one.target).target,
            next(last.target).target
        ],
        [next(last.target).target; 3]
    );
    assert!(
        run.block(next(last.target).target)
            .unwrap()
            .parameters
            .is_empty()
    );
    // All three roles are distinguished by real physical types at the
    // terminal operands, not by the identical source formation/lambda ID.
    let terminal_type = |v| {
        let EntityId::Value(v) = v else {
            panic!("owning value");
        };
        run.values[v.index()].ty.semantic_type()
    };
    assert!(terminal(zero.target).into_iter().all(|v| matches!(
        module.type_kind(terminal_type(v)),
        Some(SsaTypeKind::FunctionPointer { .. })
    )));
    let [one_g, one_f] = terminal(one.target);
    assert!(matches!(
        module.type_kind(terminal_type(one_g)),
        Some(SsaTypeKind::FunctionPointer { .. })
    ));
    assert_eq!(terminal_type(one_f), layout);
    assert_eq!(terminal(last.target).map(terminal_type), [layout, layout]);
}
