//! Ordinary conditional Break from a real application root on both Unit layouts.
use super::*;
use lang_frontend::{
    name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{check_compilation_unit_ownership, owned_compilation_unit_view},
    type_checking::{
        UnitExpressionId, UnitItemId, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

#[test]
fn ordinary_conditional_break_application_verifies_and_runs_three_lifetime_roles() {
    const ORIGINAL: &str = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, own ys: List<Int>, flags: List<Boolean>) { var f: () -> Unit = {}
for (flag in flags) { f = if (flag) ({ read(xs) }) else ({ read(ys) })
break }
val used = f() }";
    const HEALTHY: &str = "package z
fun healthy(flags: List<Boolean>) { val retained = listOf(1); for (_ in flags) {} }";
    const BAD: &str = "package z
fun identity(own item: String): String = item
fun bad(item: String): Unit { val rejected = identity(item) }";
    assert_eq!(ORIGINAL.len(), 215);
    for (extra, near) in [
        (None, false),
        (Some(HEALTHY), false),
        (Some(BAD), false),
        (None, true),
    ] {
        let mut sources = SourceMap::new();
        const MAIN: &str = "fun main(): Unit {
val none = listOf<Boolean>(); run(listOf(11), listOf(22), none)
val yes = listOf(true); run(listOf(33), listOf(44), yes)
val no = listOf(false); run(listOf(55), listOf(66), no) }";
        let selected = extra.map_or_else(
            || format!("{ORIGINAL}\n{MAIN}"),
            |_| {
                format!(
                    "package a
{ORIGINAL}\n{MAIN}"
                )
            },
        );
        let selected = if near {
            selected.replace("break }", "val extra = listOf(1); break }")
        } else {
            selected
        };
        let (id, parsed) = crate::ssa::unit_lower_test_support::parsed(
            &mut sources,
            if extra.is_some() {
                "a/a.ko"
            } else {
                "exact.ko"
            },
            &selected,
        );
        let sibling = extra
            .map(|text| crate::ssa::unit_lower_test_support::parsed(&mut sources, "z/z.ko", text));
        let inputs = match sibling.as_ref() {
            None => vec![SourceUnitInput::memory_document(id, &parsed)],
            Some((extra_id, extra_parsed)) => vec![
                SourceUnitInput::new("src", "a/a.ko", id, &parsed),
                SourceUnitInput::new("src", "z/z.ko", *extra_id, extra_parsed),
            ],
        };
        let (names_env, environment) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
            .unwrap()
            .validate()
            .unwrap();
        let raw = check_compilation_unit_types(&sources, &inputs, &names, &environment).unwrap();
        complete_compilation_unit_types(&sources, &inputs, &names, &environment, &raw).unwrap();
        let typed = raw.validate().unwrap();
        let run = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.name() == "run")
            .unwrap();
        let main = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.name() == "main")
            .unwrap()
            .id();
        let read = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.name() == "read")
            .unwrap();
        let item = UnitItemId::new(run.source_unit(), run.root());
        let jump = parsed
            .ast()
            .expressions()
            .iter()
            .find(|(_, node)| {
                matches!(
                    node.payload(),
                    lang_frontend::parser::Expression::Break { .. }
                )
            })
            .map(|(jump, _)| UnitExpressionId::new(run.source_unit(), jump))
            .unwrap();
        let ordinary =
            check_compilation_unit_ownership(&sources, &inputs, &names, &environment, &typed)
                .unwrap();
        if extra == Some(BAD) || near {
            assert!(
                ordinary
                    .diagnostics()
                    .iter()
                    .any(|row| row.code().to_string() == "L0164")
            );
            if extra == Some(BAD) {
                assert!(
                    ordinary
                        .diagnostics()
                        .iter()
                        .any(|row| row.code().to_string() == "L0133")
                );
            }
            assert!(ordinary.loans().is_empty() && ordinary.drops().is_empty());
            assert!(!ordinary.requires_named_owned_body(item));
            assert!(ordinary.validate().is_err());
            continue;
        }
        let facts = ordinary
            .conditional_break(typed.types(), item)
            .expect("ordinary sealed route");
        assert!(ordinary.requires_named_owned_body(item));
        assert_eq!(facts.jump(), jump);
        assert_eq!(facts.taken(0).unwrap().reader().0, read.id());
        assert_eq!(facts.taken(1).unwrap().reader().0, read.id());
        let wrong = UnitItemId::new(read.source_unit(), read.root());
        assert!(ordinary.conditional_break(typed.types(), wrong).is_none());
        let foreign = check_compilation_unit_types(&sources, &inputs, &names, &environment)
            .unwrap()
            .validate()
            .unwrap();
        assert!(ordinary.conditional_break(foreign.types(), item).is_none());
        let owned = ordinary.validate().expect("complete ordinary ownership");
        let view =
            owned_compilation_unit_view(&sources, &inputs, &names, &environment, &typed, &owned)
                .expect("ordinary view");
        let (mut program, entry) = super::super::lower_owned_unit_with_entry(&view, main)
            .unwrap_or_else(|error| {
                panic!("ordinary source (rooted={}): {error:?}", extra.is_some())
            });
        let function = assert_normal_main_run_reader(&program, entry);
        run_counted_native(&program, entry, extra.is_some());
        verify_actual_break_roles_and_negative(&mut program, function);
    }
}

fn assert_normal_main_run_reader(
    program: &crate::ssa::model::Program,
    entry: crate::ssa::model::FunctionId,
) -> crate::ssa::model::FunctionId {
    use crate::ssa::model::Operation;
    let module = program.module(entry.module()).unwrap();
    let entry = module.function(entry).unwrap();
    let entry_calls = entry
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::DirectCall { callee, .. } => Some(callee),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [run, yes, no] = entry_calls.as_slice() else {
        panic!("ordinary source main owns the run edge")
    };
    assert_eq!(run, yes);
    assert_eq!(run, no);
    let run_body = module.function(*run).unwrap();
    let thunks = run_body
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::ClosureConstruct { thunk, .. } => Some(thunk),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [left, right] = thunks.as_slice() else {
        panic!("two actual scoped arms")
    };
    assert_ne!(left, right);
    let readers = [left, right].map(|id| {
        let thunk = module.function(*id).unwrap();
        let calls = thunk
            .instructions
            .iter()
            .filter_map(|inst| match inst.operation {
                Operation::DirectCall { callee, .. } => Some(callee),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [reader] = calls.as_slice() else {
            panic!("each actual arm calls its normal reader")
        };
        *reader
    });
    assert_eq!(readers[0], readers[1]);
    assert_ne!(readers[0], *run);
    assert!(module.function(readers[0]).is_some());
    *run
}

fn verify_actual_break_roles_and_negative(
    program: &mut crate::ssa::model::Program,
    id: crate::ssa::model::FunctionId,
) {
    use crate::ssa::{
        model::{ClosureCaptureOperand, EntityId, Operation, TerminatorKind},
        verify::{VerifyErrorKind, verify_program},
    };
    verify_program(program).unwrap_or_else(|errors| panic!("accepted exact named SSA: {errors:?}"));
    let function = program.module(id.module()).unwrap().function(id).unwrap();
    assert_eq!(
        function
            .instructions
            .iter()
            .filter(|inst| matches!(inst.operation, Operation::Read { .. }))
            .count(),
        1
    );
    let formations = function
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
        .collect::<Vec<_>>();
    let [left, right] = formations.as_slice() else {
        panic!("two real selected formations");
    };
    assert_ne!(left.block, right.block);
    let mut checked = Vec::new();
    for formation in [left, right] {
        let Operation::ClosureConstruct {
            closure,
            thunk,
            captures,
        } = &formation.operation
        else {
            unreachable!()
        };
        let [ClosureCaptureOperand::Shared(child)] = captures.as_slice() else {
            panic!("one physical child");
        };
        let [EntityId::Value(holder)] = formation.results.as_slice() else {
            panic!("one real holder");
        };
        let block = function.block(formation.block).unwrap();
        let TerminatorKind::Branch(edge) = &block.terminator.as_ref().unwrap().kind else {
            panic!("real Break to terminal");
        };
        let tail = function.block(edge.target).unwrap();
        let holder_index = edge
            .arguments
            .iter()
            .position(|e| *e == EntityId::Value(*holder))
            .unwrap();
        assert!(edge.arguments.contains(&EntityId::Loan(*child)));
        let EntityId::Value(incoming_holder) = tail.parameters[holder_index] else {
            panic!("typed carried holder");
        };
        let tail_ops = tail
            .instructions
            .iter()
            .map(|id| function.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        let [invoke, holder_drop, root_drop] = tail_ops.as_slice() else {
            panic!("exact actual selected terminal");
        };
        assert!(
            matches!(invoke.operation, Operation::CallableInvoke { callable, ref arguments }
            if callable == incoming_holder && arguments.is_empty())
        );
        assert!(
            matches!(holder_drop.operation, Operation::Drop { owner } if owner == incoming_holder)
        );
        let Operation::Drop { owner: backing } = root_drop.operation else {
            panic!("actual backing root Drop");
        };
        assert_ne!(backing, incoming_holder);
        let roles = block
            .instructions
            .iter()
            .map(|id| function.instruction(*id).unwrap())
            .filter(|inst| {
                matches!(
                    inst.operation,
                    Operation::Drop { .. } | Operation::BorrowEnd { .. }
                )
            })
            .collect::<Vec<_>>();
        let [unselected, thin, end_element, end_provider] = roles.as_slice() else {
            panic!("real Break cleanup order");
        };
        assert!(matches!(unselected.operation, Operation::Drop { .. }));
        assert!(matches!(thin.operation, Operation::Drop { .. }));
        assert!(matches!(end_element.operation, Operation::BorrowEnd { loan } if loan != *child));
        assert!(matches!(end_provider.operation, Operation::BorrowEnd { loan } if loan != *child));
        checked.push((
            tail.id,
            holder_drop.id,
            root_drop.id,
            backing,
            *closure,
            *thunk,
        ));
    }
    assert_ne!(checked[0].4, checked[1].4);
    assert_ne!(checked[0].5, checked[1].5);
    let zero_candidates = function
        .blocks
        .iter()
        .filter(|block| {
            !checked.iter().any(|(tail, ..)| *tail == block.id)
                && block.instructions.iter().any(|id| {
                    matches!(
                        function.instruction(*id).unwrap().operation,
                        Operation::CallableInvoke { .. }
                    )
                })
        })
        .collect::<Vec<_>>();
    let [zero] = zero_candidates.as_slice() else {
        panic!("one independent zero terminal");
    };
    let zero_ops = zero
        .instructions
        .iter()
        .map(|id| &function.instruction(*id).unwrap().operation)
        .collect::<Vec<_>>();
    assert!(matches!(zero_ops.as_slice(), [
        Operation::BorrowEnd { .. }, Operation::Drop { .. }, Operation::Drop { .. },
        Operation::CallableInvoke { callable, .. }, Operation::Drop { owner },
    ] if callable == owner));

    let (tail, holder_drop, root_drop, backing, ..) = checked[0];
    let function = program
        .module_mut(id.module())
        .unwrap()
        .function_mut(id)
        .unwrap();
    let changed = &mut function.blocks[tail.index()].instructions;
    let holder_at = changed.iter().position(|id| *id == holder_drop).unwrap();
    let backing_at = changed.iter().position(|id| *id == root_drop).unwrap();
    changed.swap(holder_at, backing_at);
    let errors = verify_program(program).unwrap_err();
    assert!(errors.errors.iter().any(|error| matches!(error.kind, VerifyErrorKind::OwnerLoanConflict { value } if value == backing)), "{errors:?}");
}

#[inline(never)]
pub(super) fn run_counted_native(program: &Program, entry: FunctionId, rooted: bool) {
    use crate::native_tests::TestDirectory;
    use std::{fs, process::Command};
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let name = format!("f{}.{}", entry.index(), function.name);
    assert!(!name.contains(['"', '\\']));
    let ir = crate::llvm::render_verified_program(program).expect("regular LLVM renderer");
    let ir = format!(
        "{ir}\ndefine void @test_drive() {{\nentry:\n  call void @\"{name}\"()\n  ret void\n}}\n"
    )
    .replace("@malloc(", "@test_alloc(")
    .replace("@free(", "@test_release(");
    let dir = TestDirectory::create();
    let code = dir.join("conditional.ll");
    let harness = dir.join("lifetime.c");
    let binary = dir.join("conditional");
    fs::write(&code, ir).unwrap();
    fs::write(
        &harness,
        r#"
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
void test_drive(void);
static void *live[24];
static size_t sizes[24];
static unsigned made, released, roots;
static const int32_t expected[] = {22, 11, 44, 33, 55, 66};
void *test_alloc(size_t n) {
    assert(made < 24);
    void *p = malloc(n);
    assert(p != NULL);
    for (unsigned i = 0; i < made; ++i) assert(live[i] != p);
    live[made] = p;
    sizes[made++] = n;
    return p;
}
void test_release(void *p) {
    if (!p) return;
    unsigned i = 0;
    while (i < made && live[i] != p) ++i;
    assert(i != made);
    if (sizes[i] == sizeof(int32_t)) {
        int32_t current;
        memcpy(&current, p, sizeof current);
        assert(roots < 6 && current == expected[roots++]);
    }
    live[i] = NULL;
    ++released;
    free(p);
}
int main(void) {
    test_drive();
    assert(roots == 6 && made == released);
    puts("zero, true, false: six actual owned roots retired in order");
    return 0;
}
"#,
    )
    .unwrap();
    let linked = Command::new(crate::test_support::clang())
        .arg(code)
        .arg(harness)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(linked.status.success(), "rooted={rooted} {linked:?}");
    let ran = Command::new(binary).output().unwrap();
    assert!(
        ran.status.success() && ran.stderr.is_empty(),
        "rooted={rooted} {ran:?}"
    );
    assert_eq!(
        ran.stdout,
        b"zero, true, false: six actual owned roots retired in order\n"
    );
    eprintln!(
        "rooted={rooted}: {}",
        String::from_utf8_lossy(&ran.stdout).trim_end()
    );
}
