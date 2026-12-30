use super::*;
mod same_root_companion;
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
        assert_source_roles(&unit, module, run);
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
#[test]
fn exact_original_formed_instances_uses_distinct_slots_and_reverse_recursive_drop() {
    assert_eq!(SOURCE.len(), 440);
    for unit in [
        UnitSource::analyze("rotating-exact.ko", SOURCE),
        UnitSource::analyze_rooted("rotating-exact.ko", SOURCE),
    ] {
        let unit = unit.unwrap();
        unit.assert_frontend_clean();
        let (program, id) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module(id.module()).unwrap();
        let run = module.function(id).unwrap();
        let [zero, one, steady] = assert_source_roles(&unit, module, run);
        let llvm = crate::llvm::render_verified_program(&program).unwrap();
        let fields = |role: Variant| {
            let Some(crate::ssa::model::SsaTypeKind::ConcreteClosure {
                environment,
                captures,
                ..
            }) = module.type_kind(role.callable)
            else {
                panic!("concrete outer layout");
            };
            assert_eq!(captures.len(), 2);
            assert!(captures.iter().all(|f| f.mode == SsaCaptureMode::Owned));
            let ids = [captures[0].ty, captures[1].ty];
            assert_eq!(module.aggregate_fields(*environment), Some(ids.as_slice()));
            ids
        };
        let [first, current] = fields(steady);
        assert_eq!(first, current);
        let [one_current, one_prior] = fields(one);
        assert_eq!(one_current, current);
        assert_ne!(one_prior, current);
        assert_eq!(fields(zero), [one_prior, one_prior]);
        let glue = |ty: SsaTypeId| {
            let name = format!("@koven.drop.t{}(", ty.index());
            llvm.lines()
                .skip_while(|line| !(line.starts_with("define ") && line.contains(&name)))
                .skip(1)
                .take_while(|line| *line != "}")
                .collect::<Vec<_>>()
        };
        let calls = |ty: SsaTypeId, drops: &[&str]| {
            let callee = format!("@koven.drop.t{}(", ty.index());
            drops
                .iter()
                .filter(|line| line.contains("call ") && line.contains(&callee))
                .map(|line| line.contains("%capture1"))
                .collect::<Vec<_>>()
        };
        let steady_glue = glue(steady.callable);
        assert_eq!(
            calls(current, &steady_glue),
            [true, false],
            "prior field1 before current field0"
        );
        for index in [1, 0] {
            let field = format!("%capture{index}");
            let extract = format!("{field} = extractvalue");
            assert!(
                steady_glue.iter().any(|line| line.contains(&extract)
                    && line.trim_end().ends_with(&format!(", {index}")))
            );
            assert!(steady_glue.iter().any(|line| line.contains("call ")
                && line.contains(&format!("@koven.drop.t{}(", current.index()))
                && line.contains(&field)));
        }
        assert_eq!(calls(current, &glue(one.callable)), [false]);
        assert!(calls(current, &glue(zero.callable)).is_empty());
        let Some(crate::ssa::model::SsaTypeKind::ConcreteClosure { captures, .. }) =
            module.type_kind(current)
        else {
            panic!("nested owning instance");
        };
        let [list] = captures.as_slice() else {
            panic!("sole original List slot");
        };
        assert_eq!(list.mode, SsaCaptureMode::Owned);
        assert_eq!(calls(list.ty, &glue(current)), [false]);
        assert_eq!(
            glue(list.ty)
                .iter()
                .filter(|line| line.contains("call void @free("))
                .count(),
            1
        );
    }
}

type OuterFormation<'a> = (
    &'a crate::ssa::model::Instruction,
    SsaTypeId,
    FunctionId,
    &'a Vec<crate::ssa::model::ClosureCaptureOperand>,
);

fn physical_outer_roles<'a>(
    module: &Module,
    run: &'a crate::ssa::model::Function,
) -> (Vec<OuterFormation<'a>>, [Variant; 3]) {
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
    assert_eq!(forms.len(), 3, "one physical outer per real role");
    (forms, variants)
}

fn assert_source_roles(
    unit: &UnitSource,
    module: &Module,
    run: &crate::ssa::model::Function,
) -> [Variant; 3] {
    let (forms, variants) = physical_outer_roles(module, run);
    for (form, _, _, _) in &forms {
        let [EntityId::Value(outer)] = form.results.as_slice() else {
            panic!("one actual owning outer value");
        };
        let ops = run
            .block(form.block)
            .unwrap()
            .instructions
            .iter()
            .map(|id| run.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        let [end, actual, invoke, retire] = ops.as_slice() else {
            panic!("provider End, outer formation, invoke, destructor: {ops:?}");
        };
        assert_eq!(actual.id, form.id);
        assert!(matches!(end.operation, Operation::BorrowEnd { .. }));
        assert!(
            matches!(invoke.operation,Operation::CallableInvoke{callable,..} if callable==*outer)
        );
        assert_eq!(unit.sources().slice(invoke.origin.span()), Ok("outer()"));
        assert!(matches!(retire.operation,Operation::Drop{owner}if owner==*outer));
        assert_eq!(
            run.instructions
                .iter()
                .filter(|op| matches!(op.operation,Operation::Drop{owner}if owner==*outer))
                .count(),
            1
        );
    }
    assert_real_outer_slots(run, &forms, variants, unit, true);
    variants
}

fn assert_real_outer_slots(
    run: &crate::ssa::model::Function,
    forms: &[OuterFormation<'_>],
    variants: [Variant; 3],
    unit: &UnitSource,
    direct_join: bool,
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
    let [one_current, one_prior] = field_pair(1, one_exit.target);
    assert_eq!(one_current, deliver(one_exit, first_carried));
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
        .expect("actual first-trip guard");
    let [zero_f, zero_g] = field_pair(0, zero.target);
    let mut initial = run
        .instructions
        .iter()
        .filter(|op| matches!(op.operation, Operation::FunctionAddress { .. }));
    let thin_f = initial.next().unwrap();
    let thin_g = initial.next().unwrap();
    assert!(initial.next().is_none());
    let ast = unit.parsed().ast();
    let body = ast
        .items()
        .iter()
        .find_map(|(_, item)| {
            if item.span().start() != run.origin.span().start() {
                return None;
            }
            match item.payload() {
                Item::Function {
                    form:
                        FunctionForm::ImplicitUnitBlock(body)
                        | FunctionForm::Explicit {
                            body: FunctionBody::Block(body),
                            ..
                        },
                    ..
                } => Some(*body),
                _ => None,
            }
        })
        .expect("real source block for the SSA function");
    let Statement::Block { elements } = ast.statements().get(body).unwrap().payload() else {
        panic!("run block");
    };
    let [one, two, ..] = elements.as_slice() else {
        panic!("two actual thin declarations");
    };
    let thin_source = |statement| {
        let Statement::LocalVariable { declaration } =
            ast.statements().get(statement).unwrap().payload()
        else {
            panic!("actual lexical initializer");
        };
        let Item::Variable {
            kind: VariableKind::Var,
            initializer,
            ..
        } = ast.items().get(*declaration).unwrap().payload()
        else {
            panic!("actual rotating storage");
        };
        let initializer = ast.expressions().get(*initializer).unwrap();
        assert!(matches!(
            initializer.payload(),
            Expression::Lambda {
                move_span: Some(_),
                ..
            }
        ));
        initializer.span().start()
    };
    assert_eq!(
        [thin_f.origin.span().start(), thin_g.origin.span().start()],
        [thin_source(*one), thin_source(*two)],
    );
    assert!(only_origin(run, zero_f, result(thin_f)));
    assert!(only_origin(run, zero_g, result(thin_g)));
    assert!(only_origin(run, one_prior, result(thin_f)));
    assert_eq!(
        field_pair(2, exhausted.target),
        [deliver(exhausted, now), deliver(exhausted, old)],
        "outer field zero is current, field one is prior, independent of equal layouts"
    );
    if direct_join {
        let join = branch(exhausted.target).target;
        assert_eq!(
            [branch(zero.target).target, branch(one_exit.target).target],
            [join; 2]
        );
        assert!(run.block(join).unwrap().parameters.is_empty());
    }
}

fn only_origin(run: &crate::ssa::model::Function, value: EntityId, root: EntityId) -> bool {
    use crate::ssa::model::TerminatorKind;
    let mut work = vec![value];
    let mut seen = std::collections::BTreeSet::new();
    let mut found = false;
    while let Some(value) = work.pop() {
        if value == root {
            found = true;
            continue;
        }
        if !seen.insert(value) {
            continue;
        }
        let Some((block, ord)) = run.blocks.iter().find_map(|b| {
            b.parameters
                .iter()
                .position(|p| *p == value)
                .map(|i| (b.id, i))
        }) else {
            return false;
        };
        let mut incoming = run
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
            .filter(|e| e.target == block)
            .peekable();
        if incoming.peek().is_none() {
            return false;
        }
        work.extend(incoming.map(|e| e.arguments[ord]));
    }
    found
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
        crate::test_support::hook_writes(
            &ir.replace("@malloc(", "@observed_malloc(")
                .replace("@free(", "@observed_free("),
            "observed_write",
        ),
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

// The actual original two-provider source, through the ordinary exact route.
#[test]
fn exact_rotating_owned_outer_with_second_idle_provider_checks_ordinary_route() {
    const ORIGINAL: &str = r#"fun read(xs: List<Int>) {}
fun run(flags: List<Int>, next: List<Int>) {
            var first: move () -> Unit = move {}
            var second: move () -> Unit = move {}
            for (_ in flags) {
                second = first
                val xs = listOf(1)
                block { first = move { read(xs) } }
            }
            var outer: move () -> Unit = move { val a = first()
val b = second() }
            for (_ in next) {}
            val used = outer()
        }"#;
    assert_eq!(ORIGINAL.len(), 488);
    let near = ORIGINAL.replace(
        "val used = outer()",
        "val used = outer()\nval again = outer()",
    );
    let mut failures = Vec::new();
    for rooted in [false, true] {
        let analyze = |name: &str, source: &str| {
            if rooted {
                UnitSource::analyze_rooted(name, source)
            } else {
                UnitSource::analyze(name, source)
            }
        };
        for (label, text) in [
            ("original", ORIGINAL),
            ("near-extra-terminal", near.as_str()),
        ] {
            let unit = match analyze("rotating-outer-two-providers.ko", text) {
                Ok(unit) => unit,
                Err(error) => {
                    failures.push(format!("{rooted}/{label} FE: {error:?}"));
                    continue;
                }
            };
            unit.assert_frontend_clean();
            let plans = unit.ownership().iterations();
            let [first, second] = plans else {
                failures.push(format!(
                    "{rooted}/{label} FE provider count: {}",
                    plans.len()
                ));
                continue;
            };
            let verify = |plan: &lang_frontend::ownership_checking::UnitIterationOwnershipPlan| {
                assert_eq!(
                    plan.descriptor().provider(),
                    IterationProvider::Sequential(SequentialContainerKind::List)
                );
                assert_eq!(
                    plan.descriptor().binding(),
                    &UnitSequentialIterationBinding::Discard
                );
                assert_eq!(plan.source_access(), UnitIterationSourceAccess::Shared);
                let [fall, end] = plan.exits() else {
                    panic!("real Fallthrough and Exhaustion");
                };
                assert_eq!(
                    (fall.kind(), end.kind()),
                    (Exit::Fallthrough, Exit::Exhaustion)
                );
                let id = plan.descriptor().statement();
                let UnitLoanTarget::Place(place) = plan.source().unwrap() else {
                    panic!("actual named place");
                };
                assert!(place.is_root());
                assert_eq!(end.point(), UnitDropPoint::LoopExit(id));
                assert!(
                    end.actions()
                        .ends_with(&[Action::FinishProvider(id), Action::EndSource(id)])
                );
                place.root()
            };
            assert_ne!(verify(first), verify(second));
            assert_ne!(
                first.descriptor().statement(),
                second.descriptor().statement()
            );
            eprintln!("{rooted}/{label}: actual strict FE two qualified providers");
            match unit.lower_entry(unit.declaration("run", SymbolKind::Function)) {
                Ok((program, scope)) => {
                    crate::ssa::verify::verify_program(&program).unwrap();
                    assert_eq!(
                        label, "original",
                        "repeated terminal must not gain the scoped route"
                    );
                    let module = program.module(scope.module()).unwrap();
                    let run = module.function(scope).unwrap();
                    let (forms, variants) = physical_outer_roles(module, run);
                    assert_real_outer_slots(run, &forms, variants, &unit, false);
                    assert_second_idle_ownership_order(run);
                }
                Err(error) => {
                    let result = format!(
                        "{rooted}/{label} SSA: {error:?} at {:?}",
                        error.span.map(|span| unit.sources().slice(span))
                    );
                    if label == "original" {
                        failures.push(result);
                    } else {
                        eprintln!("{result}");
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn assert_second_idle_ownership_order(run: &crate::ssa::model::Function) {
    use crate::ssa::model::{BlockId, Operation, TerminatorKind};
    let reaches = |start: BlockId, goal: BlockId| {
        let mut pending = vec![start];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(b) = pending.pop() {
            if b == goal {
                return true;
            }
            if seen.insert(b) {
                match &run.block(b).unwrap().terminator.as_ref().unwrap().kind {
                    TerminatorKind::Branch(edge) => pending.push(edge.target),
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
        }
        false
    };
    let before = |a: &crate::ssa::model::Instruction, b: &crate::ssa::model::Instruction| {
        if a.block == b.block {
            a.id.index() < b.id.index()
        } else {
            reaches(a.block, b.block) && !reaches(b.block, a.block)
        }
    };
    let [flags, next] = run.blocks[0].parameters.as_slice() else {
        panic!("two real borrowed parameters");
    };
    let begins = |parameter| {
        run.instructions
            .iter()
            .filter(|op| {
                matches!(op.operation,
        Operation::SharedReborrow { source } if only_origin(run, EntityId::Loan(source), parameter))
            })
            .collect::<Vec<_>>()
    };
    let first = begins(*flags);
    let second = begins(*next);
    let [first] = first.as_slice() else {
        panic!("one original first provider");
    };
    assert_eq!(
        second.len(),
        3,
        "one idle provider per distinct zero/one/many owner role"
    );
    let ends = |origin| {
        run.instructions
            .iter()
            .filter(|op| {
                matches!(op.operation,
        Operation::BorrowEnd { loan } if only_origin(run, EntityId::Loan(loan), origin))
            })
            .collect::<Vec<_>>()
    };
    let first_ends = ends(first.results[0]);
    assert_eq!(first_ends.len(), 3);
    let mut joins = std::collections::BTreeSet::new();
    for begin in second {
        let first_end = first_ends.iter().filter(|end| before(end, begin)).count();
        assert_eq!(first_end, 1, "the peer provider must have already ended");
        let close = ends(begin.results[0]);
        let [close] = close.as_slice() else {
            panic!("one real idle source end");
        };
        assert!(before(begin, close));
        let (form, held) = run
            .instructions
            .iter()
            .find_map(|form| match (&form.operation, form.results.as_slice()) {
                (Operation::ClosureConstruct { captures, .. }, [EntityId::Value(held)])
                    if captures.len() == 2 && before(form, begin) =>
                {
                    Some((form, *held))
                }
                _ => None,
            })
            .expect("actual distinct outer owner enters ordinary next provider");
        assert!(form.block == begin.block || reaches(form.block, begin.block));
        let calls = run
            .instructions
            .iter()
            .filter(|call| {
                matches!(call.operation,
            Operation::CallableInvoke { callable, .. }
                if only_origin(run, EntityId::Value(callable), EntityId::Value(held)))
            })
            .collect::<Vec<_>>();
        let [call] = calls.as_slice() else {
            panic!("same actual holder invokes once");
        };
        let drops = run.instructions.iter().filter(|drop| matches!(drop.operation,
            Operation::Drop { owner } if only_origin(run, EntityId::Value(owner), EntityId::Value(held)))).collect::<Vec<_>>();
        let [drop] = drops.as_slice() else {
            panic!("same actual holder drops once");
        };
        assert!(before(close, call) && before(call, drop));
        let TerminatorKind::Branch(join) = &run
            .block(drop.block)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind
        else {
            panic!("physical selected holder must retire before role join");
        };
        assert!(join.arguments.is_empty());
        joins.insert(join.target);
    }
    assert_eq!(joins.len(), 1);
    let joined = run.block(*joins.iter().next().unwrap()).unwrap();
    assert!(joined.parameters.is_empty());
}
