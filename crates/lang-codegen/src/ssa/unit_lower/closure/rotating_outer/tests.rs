use super::*;
use crate::{native_tests::boxed_enum_tests::unit_source::UnitSource, ssa::model::EntityId};
use lang_frontend::name_resolution::SymbolKind;

#[derive(Clone, Copy)]
struct Variant {
    callable: SsaTypeId,
    thunk: FunctionId,
}

const SOURCE: &str = r#"fun read(xs: List<Int>) {}
fun run(flags: List<Int>) {
            var first: move () -> Unit = move {}
            var second: move () -> Unit = move {}
            for (_ in flags) {
                second = first
                val xs = listOf(1)
                block { first = move { read(xs) } }
            }
            var outer: move () -> Unit = move { val a = first()
val b = second() }
            val used = outer()
        }"#;

#[test]
fn exact_default_rotating_outer_keeps_distinct_physical_instances() {
    assert_eq!(SOURCE.len(), 440);
    let marked = SOURCE.replacen(
        "fun read(xs: List<Int>) {}",
        r#"fun read(xs: List<Int>) { if (xs[0] == 1) { println("read") } }"#,
        1,
    ) + r#"
fun entry(): Unit {
    println("zero"); run(listOf<Int>())
    println("one"); run(listOf(1))
    println("three"); run(listOf(1,2,3))
}
"#;
    for rooted in [false, true] {
        let analyze = |source| {
            if rooted {
                UnitSource::analyze_rooted("rotating.ko", source)
            } else {
                UnitSource::analyze("rotating.ko", source)
            }
        };
        let unit = analyze(&marked).unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("entry", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run_span = unit.declaration_span(unit.declaration("run", SymbolKind::Function));
        let run = module
            .function(entry)
            .unwrap()
            .instructions
            .iter()
            .find_map(|op| match op.operation {
                Operation::DirectCall { callee, .. } => module
                    .function(callee)
                    .filter(|function| function.origin.span() == run_span),
                _ => None,
            })
            .unwrap();
        let forms = run
            .instructions
            .iter()
            .filter_map(|op| match &op.operation {
                Operation::ClosureConstruct {
                    closure,
                    thunk,
                    captures,
                } if captures.len() == 2 => Some((op, *closure, *thunk, captures)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let variant = |role| {
            let mut lane = forms.iter().filter(|(_, _, thunk, _)| {
                module
                    .function(*thunk)
                    .unwrap()
                    .name
                    .ends_with(&format!(".role{role}.thunk"))
            });
            let (_, callable, thunk, _) = lane.next().expect("actual source bound layout");
            assert!(lane.next().is_none());
            Variant {
                callable: *callable,
                thunk: *thunk,
            }
        };
        let variants = [0, 1, 2].map(variant);
        for (form, _, _, _) in &forms {
            let [EntityId::Value(outer)] = form.results.as_slice() else {
                panic!("one outer value");
            };
            assert_eq!(
                run.instructions
                    .iter()
                    .filter(|op| matches!(op.operation,Operation::Drop{owner}if owner==*outer))
                    .count(),
                1
            );
            assert_eq!(run.instructions.iter().filter(|op|matches!(op.operation,Operation::CallableInvoke{callable,..}if callable==*outer)).count(),1);
        }
        assert_real_outer_slots(run, &forms, variants, &unit);
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        run_marked(&llvm);
        let near = SOURCE.replace(
            "val used = outer()",
            "val used = outer()\nval again = outer()",
        );
        let unit = analyze(&near).unwrap();
        unit.assert_frontend_clean();
        assert!(
            unit.lower_entry(unit.declaration("run", SymbolKind::Function))
                .is_err()
        );
    }
}
fn assert_real_outer_slots(
    run: &crate::ssa::model::Function,
    forms: &[(
        &crate::ssa::model::Instruction,
        SsaTypeId,
        FunctionId,
        &Vec<crate::ssa::model::ClosureCaptureOperand>,
    )],
    variants: [Variant; 3],
    unit: &UnitSource,
) {
    use crate::ssa::model::{ClosureCaptureOperand::Owned, Edge, Instruction, TerminatorKind};
    let inner:Vec<_>=run.instructions.iter().filter(|op|matches!(&op.operation,Operation::ClosureConstruct{captures,..}if captures.len()==1)).collect();
    let [first, second, repeated] = inner.as_slice() else {
        panic!("three actual formation roles");
    };
    let mut list_roots = std::collections::BTreeSet::new();
    for inst in [*first, *second, *repeated] {
        let Operation::ClosureConstruct { captures, .. } = &inst.operation else {
            unreachable!()
        };
        let [Owned(xs)] = captures.as_slice() else {
            panic!("owning List slot");
        };
        assert!(list_roots.insert(*xs));
        let origin = run
            .instructions
            .iter()
            .find(|op| op.results == [EntityId::Value(*xs)])
            .unwrap();
        assert_eq!(unit.sources().slice(origin.origin.span()), Ok("listOf(1)"));
        assert!(matches!(
            origin.operation,
            Operation::ContainerConstruct { .. }
        ));
    }
    assert!(
        !run.instructions
            .iter()
            .any(|op| matches!(op.operation,Operation::Drop{owner} if list_roots.contains(&owner)))
    );
    let term = |block| &run.block(block).unwrap().terminator.as_ref().unwrap().kind;
    let branch = |block| match term(block) {
        TerminatorKind::Branch(edge) => edge,
        _ => panic!("actual carrying edge"),
    };
    let pair = |block| match term(block) {
        TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } => (when_true, when_false),
        _ => panic!("actual provider guard"),
    };
    let result = |op: &Instruction| {
        assert_eq!(op.results.len(), 1);
        op.results[0]
    };
    let deliver = |edge: &Edge, input| {
        let mut matches = edge
            .arguments
            .iter()
            .enumerate()
            .filter(|(_, arg)| **arg == input);
        let actual = matches.next().map_or(input, |(i, _)| {
            run.block(edge.target).unwrap().parameters[i]
        });
        assert!(matches.next().is_none());
        actual
    };
    let first_edge = branch(first.block);
    let (second_edge, one_exit) = pair(first_edge.target);
    assert_eq!(second_edge.target, second.block);
    let first_carried = deliver(first_edge, result(first));
    let prior = deliver(second_edge, first_carried);
    let init = branch(second.block);
    let back = branch(repeated.block);
    assert_eq!(init.target, back.target);
    let now = deliver(init, result(second));
    let old = deliver(init, prior);
    let header = run.block(init.target).unwrap();
    assert_ne!(now, old);
    assert!(header.parameters.contains(&now) && header.parameters.contains(&old));
    let (again, exhausted) = pair(header.id);
    assert_eq!(again.target, repeated.block);
    let former_now = deliver(again, now);
    let former_old = deliver(again, old);
    assert_eq!(deliver(back, result(repeated)), now);
    assert_eq!(deliver(back, former_now), old);
    let old_drop = run
        .block(repeated.block)
        .unwrap()
        .instructions
        .iter()
        .filter_map(|i| match run.instruction(*i).unwrap().operation {
            Operation::Drop { owner } => Some(EntityId::Value(owner)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(old_drop, [former_old]);
    let field_pair = |role: usize, expected_block| {
        let (op, _, _, fields) = forms
            .iter()
            .find(|(_, ty, thunk, _)| {
                *ty == variants[role].callable && *thunk == variants[role].thunk
            })
            .unwrap();
        assert_eq!(op.block, expected_block);
        let [Owned(a), Owned(b)] = fields.as_slice() else {
            panic!("owned outer fields");
        };
        [EntityId::Value(*a), EntityId::Value(*b)]
    };
    let [one_current, _] = field_pair(1, one_exit.target);
    assert_eq!(one_current, deliver(one_exit, first_carried));
    assert_eq!(
        field_pair(2, exhausted.target),
        [deliver(exhausted, now), deliver(exhausted, old)],
        "outer field zero is current, field one is prior, independent of equal layouts"
    );
}

fn run_marked(ir: &str) {
    use crate::native_tests::{TestDirectory, boxed_enum_tests::assert_success};
    let directory = TestDirectory::create();
    let input = directory.join("rotating.ll");
    let hook = directory.join("count.c");
    let output = directory.join("rotating");
    assert!(ir.contains("@malloc(") && ir.contains("@free(") && ir.contains("@write("));
    std::fs::write(
        &input,
        ir.replace("@malloc(", "@observed_malloc(")
            .replace("@free(", "@observed_free(")
            .replace("@write(", "@observed_write("),
    )
    .unwrap();
    std::fs::write(
        &hook,
        br#"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static void *live[6];
static int made, freed, reads, phase;
static const size_t sizes[]={4,4,12,4,4,4};
static const int order[]={1,0,3,4,5,2};
void *observed_malloc(size_t size) {
    fprintf(stderr,"alloc #%d size=%zu phase=%d\n",made,size,phase);
    assert(made<6 && size==sizes[made] && phase==(made<2?2:3));
    if (made==5) assert(freed==3 && !live[3] && live[4]);
    void *p=malloc(size);
    assert(p);
    for(int i=0;i<made;i++) assert(live[i]!=p);
    live[made++]=p;
    return p;
}
void observed_free(void *p) {
    int id=-1;
    for(int i=0;i<made;i++) if(live[i]==p) id=i;
    fprintf(stderr,"free #%d reads=%d\n",id,reads);
    assert(freed<6 && p && id==order[freed]);
    if (id==3) assert(made==5 && reads==1 && live[4] && !live[5]);
    if (id==4) assert(reads==3 && live[5]);
    if (id==5) assert(reads==3 && !live[4]);
    live[order[freed++]]=NULL;
    free(p);
}
ssize_t observed_write(int fd,const void *data,size_t size) {
    if(fd==STDOUT_FILENO && size==4 && !memcmp(data,"zero",size))
        assert(phase++==0 && made==0 && freed==0 && reads==0);
    if(fd==STDOUT_FILENO && size==3 && !memcmp(data,"one",size))
        assert(phase++==1 && made==0 && freed==0 && reads==0);
    if(fd==STDOUT_FILENO && size==5 && !memcmp(data,"three",size))
        assert(phase++==2 && made==2 && freed==2 && reads==1);
    if(fd==STDOUT_FILENO && size==4 && !memcmp(data,"read",size)){
        fprintf(stderr,"read #%d phase=%d freed=%d\n",reads,phase,freed);
        if(reads==0) assert(phase==2 && live[0] && live[1] && freed==0);
        else assert(phase==3 && freed==3 && !live[3] && live[4] && live[5]);
        reads++;
    }
    return write(fd,data,size);
}
__attribute__((destructor)) static void check(void){
    assert(made==6 && freed==6 && reads==3 && phase==3);
    for(int i=0;i<6;i++) assert(!live[i]);
}
"#,
    )
    .unwrap();
    let linked = std::process::Command::new(crate::test_support::ir_clang())
        .arg(input)
        .arg(hook)
        .arg("-o")
        .arg(&output)
        .output()
        .unwrap();
    assert!(linked.status.success(), "{linked:?}");
    let mut ran = std::process::Command::new(output).output().unwrap();
    let trace = std::str::from_utf8(&ran.stderr).unwrap();
    let expected = "alloc #0 size=4 phase=2
alloc #1 size=4 phase=2
read #0 phase=2 freed=0
free #1 reads=1
free #0 reads=1
alloc #2 size=12 phase=3
alloc #3 size=4 phase=3
alloc #4 size=4 phase=3
free #3 reads=1
alloc #5 size=4 phase=3
read #1 phase=3 freed=3
read #2 phase=3 freed=3
free #4 reads=3
free #5 reads=3
free #2 reads=3
";
    assert_eq!(
        trace,
        expected,
        "actual allocator trace, status {:?}, stdout {}",
        ran.status,
        String::from_utf8_lossy(&ran.stdout)
    );
    ran.stderr.clear(); // Exact deliberate diagnostics verified above.
    assert_success(
        &ran,
        b"zero
one
read
three
read
read
",
    );
}
