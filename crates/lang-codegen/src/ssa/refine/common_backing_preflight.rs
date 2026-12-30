//! Read-only check of a sealed same-backing replacement against the concrete declaration plan.
use super::*;
use lang_frontend::{
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode},
    type_checking::{IntrinsicTypeConstructor, UnitStatementId},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct CommonBackingPreflight {
    pub formations: [(UnitExpressionId, SsaTypeId, FunctionId); 3],
    pub drops: [usize; 3],
    pub final_call: UnitExpressionId,
}

pub(super) fn outer_scope(inputs: &RefineInputs<'_>) -> Option<UnitStatementId> {
    let RefineBody::Block(block) = inputs.body else {
        return None;
    };
    (inputs.function_item.is_some()
        && inputs.receiver.is_none()
        && inputs.borrow_return.is_none()
        && inputs.carrier_return.is_none()
        && inputs.typed.types().get(inputs.return_type)
            == Some(&UnitTypeKind::Builtin(BuiltinType::Unit)))
    .then_some(UnitStatementId::new(inputs.source_unit, block))
}

pub(super) fn inspect(inputs: &RefineInputs<'_>) -> Option<CommonBackingPreflight> {
    let scope = outer_scope(inputs)?;
    let receipt = inputs.owned.common_backing_cleanup(scope)?;
    let (binder, backing) = receipt.owners();
    let [_, rhs, final_call] = receipt.points();
    let [left, right] = receipt.branches();
    let [old, left, right] = [receipt.earlier(), left[0], right[0]];
    if [old, left, right, rhs, final_call]
        .iter()
        .any(|id| id.source_unit() != inputs.source_unit)
        || binder.source_unit() != inputs.source_unit
        || backing.source_unit() != inputs.source_unit
        || receipt.scope() != scope
        || !matches!(
            inputs.typed.types().get(inputs.typed.symbol_type(backing)?),
            Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::List, arguments })
                if matches!(arguments.as_slice(), [item] if inputs.typed.types().get(*item)
                    == Some(&UnitTypeKind::Builtin(BuiltinType::Int)))
        )
    {
        return None;
    }
    let formation = |id| {
        let plan = inputs.callables.get(&id)?;
        let [capture] = plan.captures.as_slice() else {
            return None;
        };
        (capture.symbol == backing
            && capture.mode == ClosureCaptureMode::Shared
            && capture.effect == ClosureCaptureEffect::Borrow)
            .then_some((id, plan.callable, plan.thunk))
    };
    let formations = [formation(old)?, formation(left)?, formation(right)?];
    if formations.iter().enumerate().any(|(i, &(id, ty, thunk))| {
        formations[..i]
            .iter()
            .any(|&(prior, prior_ty, prior_thunk)| {
                id == prior || ty == prior_ty || thunk == prior_thunk
            })
    }) {
        return None;
    }
    let ast = inputs.parsed.ast().expressions();
    let node = ast.get(final_call.expression()).ok()?;
    let Expression::Call {
        callee, arguments, ..
    } = node.payload()
    else {
        return None;
    };
    let callee = ast.get(*callee).ok()?;
    let reference = inputs
        .references
        .get(&(callee.span().start(), callee.span().end()));
    let call = inputs.typed.call(final_call)?;
    if !matches!(callee.payload(), Expression::Name)
        || reference != Some(&binder)
        || !arguments.is_empty()
        || !call.arguments().is_empty()
        || call.target() != UnitCallTarget::FunctionValue
        || call.receiver().is_some()
        || call.borrow_return().is_some()
        || call.aborts()
        || inputs
            .typed
            .types()
            .get(inputs.typed.expression_type(final_call)?)
            != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
    {
        return None;
    }
    let rows = receipt.rows();
    let expected = [
        (
            UnitDropPoint::AfterExpression(rhs),
            UnitDropTarget::Named(binder),
        ),
        (
            UnitDropPoint::CallReturn(final_call),
            UnitDropTarget::Named(binder),
        ),
        (
            UnitDropPoint::CallReturn(final_call),
            UnitDropTarget::Named(backing),
        ),
    ];
    if !rows.windows(2).all(|pair| pair[0].0 < pair[1].0)
        || rows
            .iter()
            .zip(expected)
            .any(|((ordinal, row), (point, target))| {
                inputs.owned.drops().get(*ordinal) != Some(row)
                    || row.point() != point
                    || row.target() != target
            })
    {
        return None;
    }
    Some(CommonBackingPreflight {
        formations,
        drops: rows.map(|(ordinal, _)| ordinal),
        final_call,
    })
}

#[cfg(test)]
const SOURCE: &str = "fun read(items: List<Int>) {}
fun run(own xs: List<Int>, flag: Boolean) {
    var f: () -> Unit = { read(xs) }
    f = if (flag) {
        val left: () -> Unit = { read( xs ) }
        val prior = f()
        left
    } else {
        val right: () -> Unit = { read(  xs  ) }
        val prior = f( )
        right
    }
    val used = f(  )
}";

#[test]
fn common_backing_default_verifies_exact_typed_arm_ownership() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::model::{ClosureCaptureOperand, Operation, TerminatorKind},
    };
    use lang_frontend::name_resolution::SymbolKind;

    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("common-backing.ko", SOURCE)
        } else {
            UnitSource::analyze("common-backing.ko", SOURCE)
        }
        .unwrap();
        let declaration = unit.declaration("run", SymbolKind::Function);
        let (program, entry) = unit
            .lower_entry(declaration)
            .unwrap_or_else(|error| panic!("rooted={rooted}: {error:?}"));
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let fun = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let start = fun.block(fun.entry_block().unwrap()).unwrap();
        let [xs, _] = start.parameters[..] else {
            panic!("original owned list and selector")
        };
        let formation = start
            .instructions
            .iter()
            .find_map(|id| {
                let inst = fun.instruction(*id).unwrap();
                matches!(&inst.operation, Operation::ClosureConstruct { .. }).then_some(inst)
            })
            .expect("real old formation before selector");
        let [old] = formation.results[..] else {
            panic!("original closure owner")
        };
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &start.terminator.as_ref().unwrap().kind
        else {
            panic!("one actual branch")
        };
        let mut types = Vec::new();
        let mut joined = None;
        for edge in [when_true, when_false] {
            let arm = fun.block(edge.target).unwrap();
            let forwarded = |entity| {
                let position = edge
                    .arguments
                    .iter()
                    .position(|arg| *arg == entity)
                    .unwrap();
                let EntityId::Value(arm_value) = arm.parameters[position] else {
                    panic!("physical owner forwarded")
                };
                arm_value
            };
            let old = forwarded(old);
            let xs = forwarded(xs);
            let ops = arm
                .instructions
                .iter()
                .map(|inst| fun.instruction(*inst).unwrap())
                .collect::<Vec<_>>();
            let [
                place,
                loan,
                fresh,
                old_call,
                old_drop,
                fresh_call,
                fresh_drop,
                source_drop,
            ] = ops.as_slice()
            else {
                panic!("unexpected arm sequence: {ops:?}")
            };
            assert_eq!(place.operation, Operation::RootPlace { owner: xs });
            let [EntityId::Loan(capture)] = loan.results[..] else {
                panic!("actual shared capture")
            };
            let Operation::ClosureConstruct {
                closure,
                thunk,
                captures,
            } = &fresh.operation
            else {
                panic!("concrete fresh closure")
            };
            assert_eq!(captures, &[ClosureCaptureOperand::Shared(capture)]);
            let [EntityId::Value(current)] = fresh.results[..] else {
                panic!("selected owner")
            };
            types.push((*closure, *thunk));
            assert_eq!(
                old_call.operation,
                Operation::CallableInvoke {
                    callable: old,
                    arguments: vec![]
                }
            );
            assert_eq!(old_drop.operation, Operation::Drop { owner: old });
            assert_eq!(
                fresh_call.operation,
                Operation::CallableInvoke {
                    callable: current,
                    arguments: vec![]
                }
            );
            assert_eq!(fresh_drop.operation, Operation::Drop { owner: current });
            assert_eq!(source_drop.operation, Operation::Drop { owner: xs });
            let TerminatorKind::Branch(next) = &arm.terminator.as_ref().unwrap().kind else {
                panic!("Unit-only continuation")
            };
            assert!(next.arguments.is_empty());
            if let Some(first) = joined.replace(next.target) {
                assert_eq!(first, next.target);
            }
        }
        assert_ne!(types[0].0, types[1].0);
        assert_ne!(types[0].1, types[1].1);
    }
}

#[test]
fn common_backing_native_keeps_one_list_live_for_both_calls() {
    use crate::native_tests::{
        TestDirectory,
        boxed_enum_tests::{assert_success, unit_source::UnitSource, write_counted_allocations},
    };
    use lang_frontend::name_resolution::SymbolKind;
    use std::{fs::OpenOptions, io::Write, process::Command};

    // Variant of the exact source: retain the same replacement and call boundaries,
    // adding only a read-only observation and a scalar marker per physical thunk.
    let source = SOURCE
        .replace(
            "fun read(items: List<Int>) {}",
            r#"fun read(items: List<Int>, phase: Int) {
    if (items[0] == 7) {
        if (phase == 0) { println("old") }
        else { if (phase == 1) { println("left") } else { println("right") } }
    }
}"#,
        )
        .replace("read(xs)", "read(xs, 0)")
        .replace("read( xs )", "read( xs, 1 )")
        .replace("read(  xs  )", "read(  xs, 2  )");
    let source =
        format!("{source}\nfun entry(): Unit {{ run(listOf(7), true); run(listOf(7), false) }}");
    let unit = UnitSource::analyze("common-backing-native.ko", &source).unwrap();
    unit.assert_frontend_clean();
    let entry = unit.declaration("entry", SymbolKind::Function);
    let (program, entry) = unit.lower_entry(entry).unwrap();
    let ir = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();

    // Closure environments have inline physical storage. Each call of run allocates
    // only its List backing, and every observable write must see that backing live.
    let directory = TestDirectory::create();
    let ir_path = directory.join("common-backing.ll");
    let counter = directory.join("counter.c");
    let executable = directory.join("common-backing");
    assert!(
        ir.contains("@write("),
        "must exercise the native output ABI"
    );
    write_counted_allocations(
        &crate::test_support::hook_writes(&ir, "counted_write"),
        2,
        Some(&[0, 1]),
        &ir_path,
        &counter,
    );
    OpenOptions::new()
        .append(true)
        .open(&counter)
        .unwrap()
        .write_all(
            br#"
#include <unistd.h>
ssize_t counted_write(int fd, const void *bytes, size_t size) {
    if (fd == STDOUT_FILENO) {
        assert(allocations == releases + 1);
        assert(live[releases]);
    }
    return write(fd, bytes, size);
}
"#,
        )
        .unwrap();

    let linked = Command::new(crate::test_support::ir_clang())
        .arg(ir_path)
        .arg(counter)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(linked.status.success(), "{linked:?}");
    let output = Command::new(executable).output().unwrap();
    assert_success(&output, b"old\nleft\nold\nright\n");
}

#[test]
fn common_backing_default_does_not_admit_distinct_roots_or_unsealed_bodies() {
    use crate::{native_tests::boxed_enum_tests::unit_source::UnitSource, ssa::LoweringErrorKind};
    use lang_frontend::name_resolution::SymbolKind;

    let other_root = SOURCE
        .replace(
            "own xs: List<Int>, flag",
            "own xs: List<Int>, own ys: List<Int>, flag",
        )
        .replace("read(  xs  )", "read(  ys  )");
    let other_order = SOURCE.replace(
        "val left: () -> Unit = { read( xs ) }\n        val prior = f()",
        "val prior = f()\n        val left: () -> Unit = { read( xs ) }",
    );
    for source in [other_root, other_order] {
        for rooted in [false, true] {
            let unit = if rooted {
                UnitSource::analyze_rooted("unsealed-backing.ko", &source)
            } else {
                UnitSource::analyze("unsealed-backing.ko", &source)
            }
            .unwrap();
            unit.assert_frontend_clean();
            let (lowered, routes) = super::observe_routing(|| {
                unit.lower_entry(unit.declaration("run", SymbolKind::Function))
            });
            assert!(!routes.iter().any(|name| name.starts_with("run")));
            assert!(matches!(
                lowered,
                Err(error) if error.kind == LoweringErrorKind::UnsupportedNode
            ));
        }
    }
}
