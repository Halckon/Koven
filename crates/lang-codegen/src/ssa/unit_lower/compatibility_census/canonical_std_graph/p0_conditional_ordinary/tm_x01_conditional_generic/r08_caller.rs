//! Source-qualified strict caller checks separate from the original ledger
//! observations. The fixtures lower actual source, not a hand plan.
use super::*;
use crate::ssa::model::{
    EntityId, FunctionId, LoanKind, Origin, ScalarConstant, SsaTypeKind, TerminatorKind,
};
use lang_frontend::source::Span;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Variant {
    Original,
    Renamed,
    Reversed,
}
impl Variant {
    pub(super) fn worker_name(self) -> &'static str {
        if self == Self::Renamed {
            "choose"
        } else {
            "pick"
        }
    }

    pub(super) fn prepare(self, source: &str) -> String {
        match self {
            Self::Original => source.to_owned(),
            Self::Renamed => source
                .replace("pick", "choose")
                .replace("val l =", "val first =")
                .replace("println(l)", "println(first)")
                .replace("val r =", "val second =")
                .replace("println(r)", "println(second)"),
            Self::Reversed => {
                let old = "if (flag) a else b";
                assert_eq!(source.matches(old).count(), 1);
                source.replace(old, "if (flag) b else a")
            }
        }
    }
}

pub(super) fn log_tape(program: &Program, entry: FunctionId, span: Span) {
    let caller = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    assert_eq!(caller.origin, Origin::Source(span));
    println!("R08 caller actual FID={entry:?}");
    for block in &caller.blocks {
        println!("R08 caller actual block={block:?}");
        for id in &block.instructions {
            println!(
                "R08 caller actual instruction={:?}",
                caller.instruction(*id).unwrap()
            );
        }
    }
}

#[test]
#[ignore = "D10 R08 ordinary strict caller route; actual SSA/LLVM physical assertion"]
fn r08_string_caller_strict_single() {
    inspect(Case::String, false, false, false, true, Variant::Original);
}
#[test]
#[ignore = "D10 R08 ordinary strict caller route; actual SSA/LLVM physical assertion"]
fn r08_string_caller_strict_project() {
    inspect(Case::String, false, true, false, true, Variant::Original);
}
#[test]
#[ignore = "D10 R08 renamed actual source strict route"]
fn r08_string_caller_renamed_single() {
    inspect(Case::String, false, false, false, true, Variant::Renamed);
}
#[test]
#[ignore = "D10 R08 renamed actual source strict route"]
fn r08_string_caller_renamed_project() {
    inspect(Case::String, false, true, false, true, Variant::Renamed);
}

#[test]
#[ignore = "D10 R08 explicit-worker gate remains a separate Compatibility control"]
fn r08_string_explicit_outside_single() {
    inspect(Case::String, true, false, false, true, Variant::Original);
}
#[test]
#[ignore = "D10 R08 explicit-worker gate remains a separate Compatibility control"]
fn r08_string_explicit_outside_project() {
    inspect(Case::String, true, true, false, true, Variant::Original);
}

#[test]
#[ignore = "D10 R08 adjacent legal reversed worker: exact known MissingFact boundary, not supported"]
fn r08_string_reversed_worker_outside_single() {
    inspect(Case::String, false, false, false, true, Variant::Reversed);
}
#[test]
#[ignore = "D10 R08 adjacent legal reversed worker: exact known MissingFact boundary, not supported"]
fn r08_string_reversed_worker_outside_project() {
    inspect(Case::String, false, true, false, true, Variant::Reversed);
}

/// Exact actual negative boundary (not a successful Compatibility program).
/// Names/types and ordinary ownership are checked before this observer.
pub(super) fn assert_reversed_boundary(
    lowered: Result<(Program, FunctionId), crate::ssa::lowering_support::LoweringError>,
    routes: &Counts,
    visited: bool,
    span: Span,
    sources: &SourceMap,
) {
    use crate::ssa::lowering_support::LoweringErrorKind;
    assert!(
        visited,
        "actual worker must have reached the route classifier"
    );
    let error = match lowered {
        Err(error) => error,
        Ok(_) => panic!("newly supported reversed worker requires a distinct delivery review"),
    };
    assert_eq!(error.kind, LoweringErrorKind::MissingFact);
    assert_eq!(error.span, Some(span));
    assert_eq!(sources.slice(span), Ok("if (flag) b else a"));
    assert!(
        routes.is_empty(),
        "failed Unit has no completed canonical route receipt"
    );
    println!(
        "R08 adjacent reversed worker: exact {error:?} at authored control; ordinary names/types/ownership clean, SSA/LLVM/native not executed"
    );
}

pub(super) fn assert_caller(
    program: &Program,
    entry: FunctionId,
    worker_span: Span,
    caller_span: Span,
    checks: (&Counts, bool),
) {
    let (routes, outside) = checks;
    let module = program.module(entry.module()).unwrap();
    let caller = module.function(entry).unwrap();
    let [worker] = module
        .functions
        .iter()
        .filter(|f| f.origin == Origin::Source(worker_span))
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact worker source identity")
    };
    assert_eq!(caller.origin, Origin::Source(caller_span));
    for (function, span) in [(caller, caller_span), (worker, worker_span)] {
        let key = (function.name.clone(), span.start(), span.end());
        let expected = if outside { "compatibility" } else { "refine" };
        let other = if outside { "refine" } else { "compatibility" };
        assert!(
            routes.get(expected).is_some_and(|r| r.contains(&key)),
            "actual {expected} not selected for {key:?}"
        );
        assert!(!routes.get(other).is_some_and(|r| r.contains(&key)));
    }
    if outside {
        return;
    }
    let [string] = worker.return_types.as_slice() else {
        panic!("one actual String result")
    };
    assert_eq!(module.type_kind(*string), Some(&SsaTypeKind::StringOwner));
    assert_eq!(
        tape(caller, worker.id(), caller_span),
        Some(()),
        "actual exact caller operand and cleanup tape"
    );
    // Mutate only the independent physical copy, not the compiler/verifier
    // or the sealed FE facts. A same-type wrong arm/root cannot pass.
    let mut wrong = caller.clone();
    let call = wrong
        .instructions
        .iter_mut()
        .find(|i| matches!(i.operation, Operation::DirectCall { .. }))
        .unwrap();
    let Operation::DirectCall { arguments, .. } = &mut call.operation else {
        unreachable!()
    };
    arguments.swap(1, 2);
    assert!(tape(&wrong, worker.id(), caller_span).is_none());
    let mut wrong = caller.clone();
    let call = wrong
        .instructions
        .iter_mut()
        .find(|i| matches!(i.operation, Operation::DirectCall { .. }))
        .unwrap();
    let Operation::DirectCall { callee, .. } = &mut call.operation else {
        unreachable!()
    };
    *callee = entry;
    assert!(tape(&wrong, worker.id(), caller_span).is_none());
    let mut wrong = caller.clone();
    let mut drops = wrong
        .instructions
        .iter_mut()
        .filter(|i| matches!(i.operation, Operation::Drop { .. }));
    let Operation::Drop { owner: first } = drops.next().unwrap().operation else {
        unreachable!()
    };
    let Operation::Drop { owner: second } = &mut drops.next().unwrap().operation else {
        unreachable!()
    };
    *second = first;
    assert!(tape(&wrong, worker.id(), caller_span).is_none());
    let mut wrong = caller.clone();
    let end = wrong
        .instructions
        .iter_mut()
        .find(|i| matches!(i.operation, Operation::BorrowEnd { .. }))
        .unwrap();
    let Operation::BorrowEnd { loan } = end.operation else {
        unreachable!()
    };
    let second_end = wrong
        .instructions
        .iter_mut()
        .filter(|i| matches!(i.operation, Operation::BorrowEnd { .. }))
        .nth(1)
        .unwrap();
    second_end.operation = Operation::BorrowEnd { loan };
    assert!(tape(&wrong, worker.id(), caller_span).is_none());
}

// Bounded straight-line caller. All result/operand IDs originate in the
// actual SSA instruction, never in declaration spelling or assumed numbering.
fn tape(caller: &Function, worker: FunctionId, scope: Span) -> Option<()> {
    let [block] = caller.blocks.as_slice() else {
        return None;
    };
    if !block.parameters.is_empty()
        || caller.entry_block() != Some(block.id)
        || !matches!(&block.terminator.as_ref()?.kind,TerminatorKind::Return{values} if values.is_empty())
        || block.instructions.len() != 24
        || caller.instructions.len() != 24
    {
        return None;
    }
    let mut roots = BTreeSet::new();
    let mut loans = BTreeSet::new();
    for (pair, (flag, left, right)) in block.instructions.chunks_exact(12).zip([
        (true, b"left".as_slice(), b"discard-right".as_slice()),
        (false, b"discard-left".as_slice(), b"right".as_slice()),
    ]) {
        let rows = pair
            .iter()
            .map(|id| caller.instruction(*id))
            .collect::<Option<Vec<_>>>()?;
        let [
            constant,
            flag_root,
            flag_begin,
            a,
            b,
            call,
            flag_end,
            result_root,
            result_begin,
            output,
            result_end,
            drop,
        ] = rows.as_slice()
        else {
            return None;
        };
        if rows
            .iter()
            .any(|row| !matches!(row.origin,Origin::Source(span) if inside(scope,span)))
        {
            return None;
        }
        let [EntityId::Value(flag_id)] = constant.results.as_slice() else {
            return None;
        };
        let [EntityId::Place(flag_place)] = flag_root.results.as_slice() else {
            return None;
        };
        let [EntityId::Loan(flag_loan)] = flag_begin.results.as_slice() else {
            return None;
        };
        let [EntityId::Value(a_id)] = a.results.as_slice() else {
            return None;
        };
        let [EntityId::Value(b_id)] = b.results.as_slice() else {
            return None;
        };
        let [EntityId::Value(returned)] = call.results.as_slice() else {
            return None;
        };
        let [EntityId::Place(result_place)] = result_root.results.as_slice() else {
            return None;
        };
        let [EntityId::Loan(result_loan)] = result_begin.results.as_slice() else {
            return None;
        };
        if ![*flag_id, *a_id, *b_id, *returned]
            .into_iter()
            .all(|x| roots.insert(x))
            || ![*flag_loan, *result_loan]
                .into_iter()
                .all(|x| loans.insert(x))
            || !matches!(constant.operation,Operation::Constant(ScalarConstant::Boolean(v)) if v==flag)
            || !matches!(flag_root.operation,Operation::RootPlace{owner} if owner==*flag_id)
            || !matches!(flag_begin.operation,Operation::BorrowBegin{place,kind:LoanKind::Shared} if place==*flag_place)
            || !matches!(&a.operation,Operation::StringLiteral{bytes,..} if bytes==left)
            || !matches!(&b.operation,Operation::StringLiteral{bytes,..} if bytes==right)
            || !matches!(&call.operation,Operation::DirectCall{callee,receiver:None,arguments} if *callee==worker && arguments==&[EntityId::Loan(*flag_loan),EntityId::Value(*a_id),EntityId::Value(*b_id)])
            || !matches!(flag_end.operation,Operation::BorrowEnd{loan} if loan==*flag_loan)
            || !matches!(result_root.operation,Operation::RootPlace{owner} if owner==*returned)
            || !matches!(result_begin.operation,Operation::BorrowBegin{place,kind:LoanKind::Shared} if place==*result_place)
            || !matches!(output.operation,Operation::PrintString{value} if value==*result_loan)
            || !matches!(result_end.operation,Operation::BorrowEnd{loan} if loan==*result_loan)
            || !matches!(drop.operation,Operation::Drop{owner} if owner==*returned)
            || [flag_end, output, result_end, drop]
                .iter()
                .any(|r| !r.results.is_empty())
        {
            return None;
        }
    }
    Some(())
}
