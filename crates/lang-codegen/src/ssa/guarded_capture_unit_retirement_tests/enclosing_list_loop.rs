//! Exact nearest legal alternative for a child borrowing an owned List field.
use crate::{
    native_tests::boxed_enum_tests::unit_source::UnitSource,
    ssa::model::{
        BlockId, ClosureCaptureOperand, Edge, EntityId, Function, Instruction, Operation,
        TerminatorKind,
    },
};
use lang_frontend::name_resolution::SymbolKind;

const SOURCE: &str = r#"fun read(xs: List<Int>) {}
fun run(own xs: List<Int>) {
            val outer: move () -> Unit = move {
                var f: () -> Unit = { read(xs) }
                for (_ in listOf(1)) {}
                val used = f()
            }
            val used = outer()
        }"#;

#[test]
fn exact_enclosing_owned_list_loop_contract_borrows_same_field_through_exhaustion() {
    for unit in [
        UnitSource::analyze("enclosing-owned-list-loop.ko", SOURCE),
        UnitSource::analyze_rooted("enclosing-owned-list-loop.ko", SOURCE),
    ] {
        let unit = unit.unwrap();
        unit.assert_frontend_clean();
        assert_eq!(unit.ownership().iterations().len(), 1);
        let (program, id) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap_or_else(|e| panic!("{e:?} at {:?}", e.span.map(|s| unit.sources().slice(s))));
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module(id.module()).unwrap();
        let run = module.function(id).unwrap();
        let [EntityId::Value(xs)] = run.blocks[0].parameters.as_slice() else {
            panic!("one owned List input");
        };
        let (outer_form, outer) = run
            .instructions
            .iter()
            .find_map(|op| match &op.operation {
                Operation::ClosureConstruct {
                    captures, thunk, ..
                } if captures.as_slice() == [ClosureCaptureOperand::Owned(*xs)] => {
                    Some((op, module.function(*thunk).unwrap()))
                }
                _ => None,
            })
            .expect("parent owns the actual original argument, not the idle List");
        let [outer_value] = outer_form.results.as_slice() else {
            panic!("physical outer closure");
        };
        assert_eq!(run.instructions.iter().filter(|op| matches!(op.operation,Operation::Drop{owner} if EntityId::Value(owner)==*outer_value)).count(),1);
        assert!(
            !run.instructions
                .iter()
                .any(|op| matches!(op.operation,Operation::Drop{owner} if owner==*xs))
        );
        let [EntityId::Loan(environment)] = outer.blocks[0].parameters.as_slice() else {
            panic!("ordinary readonly parent environment");
        };
        let field = outer
            .instructions
            .iter()
            .find_map(|op| match (&op.operation, op.results.as_slice()) {
                (Operation::SharedFieldLoan { base, field: 0 }, [EntityId::Loan(field)])
                    if base == environment =>
                {
                    Some(*field)
                }
                _ => None,
            })
            .expect("real List field of the parent");
        let (child, child_loan) = outer
            .instructions
            .iter()
            .find_map(|op| match &op.operation {
                Operation::ClosureConstruct { captures, .. } => match captures.as_slice() {
                    [ClosureCaptureOperand::Shared(loan)] => Some((op, *loan)),
                    _ => None,
                },
                _ => None,
            })
            .expect("child borrows, never owns the List");
        assert!(
            outer
                .instructions
                .iter()
                .any(|op| op.results == [EntityId::Loan(child_loan)]
                    && matches!(op.operation,Operation::SharedReborrow{source}if source==field))
        );
        let [child_value] = child.results.as_slice() else {
            panic!("actual child construction");
        };

        let is = |inst: &Instruction, text| unit.sources().slice(inst.origin.span()) == Ok(text);
        let call = outer
            .instructions
            .iter()
            .find(|op| is(op, "f()") && matches!(op.operation, Operation::CallableInvoke { .. }))
            .expect("the actual terminal f call");
        let Operation::CallableInvoke { callable, .. } = call.operation else {
            unreachable!()
        };
        assert!(from_only(outer, EntityId::Value(callable), *child_value));
        let header = outer
            .blocks
            .iter()
            .find(|block| match &block.terminator.as_ref().unwrap().kind {
                TerminatorKind::Conditional { when_true, .. } => {
                    reaches(outer, when_true.target, block.id)
                }
                _ => false,
            })
            .expect("ordinary idle provider loop backedge");
        let TerminatorKind::Conditional { when_false, .. } =
            &header.terminator.as_ref().unwrap().kind
        else {
            unreachable!()
        };
        assert_ne!(child.block, call.block);
        assert!(reaches(outer, child.block, header.id));
        assert!(reaches(outer, when_false.target, call.block));
        assert!(!reaches(outer, when_false.target, child.block));

        let drops:Vec<_>=outer.instructions.iter().filter(|op|matches!(op.operation,Operation::Drop{owner} if from_only(outer,EntityId::Value(owner),*child_value))).collect();
        let [retire] = drops.as_slice() else {
            panic!("exactly one child destruction");
        };
        assert!(ordered(outer, call, retire));
        let field_ends:Vec<_>=outer.instructions.iter().filter(|op| matches!(op.operation,Operation::BorrowEnd{loan} if from_only(outer,EntityId::Loan(loan),EntityId::Loan(field)))).collect();
        let [end] = field_ends.as_slice() else {
            panic!("exactly one retirement of the parent field loan");
        };
        assert!(ordered(outer, retire, end));
    }
}

fn edges(function: &Function, block: BlockId) -> [Option<&Edge>; 2] {
    match &function
        .block(block)
        .unwrap()
        .terminator
        .as_ref()
        .unwrap()
        .kind
    {
        TerminatorKind::Branch(edge) => [Some(edge), None],
        TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } => [Some(when_true), Some(when_false)],
        _ => [None, None],
    }
}
fn reaches(function: &Function, start: BlockId, target: BlockId) -> bool {
    let mut work = vec![start];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(block) = work.pop() {
        if block == target {
            return true;
        }
        if seen.insert(block) {
            work.extend(
                edges(function, block)
                    .into_iter()
                    .flatten()
                    .map(|edge| edge.target),
            );
        }
    }
    false
}
fn ordered(function: &Function, before: &Instruction, after: &Instruction) -> bool {
    if before.block == after.block {
        before.id.index() < after.id.index()
    } else {
        reaches(function, before.block, after.block)
            && !reaches(function, after.block, before.block)
    }
}
// Follow only real SSA block arguments. Every predecessor must lead back to
// the requested defining value; a different definition or an unseeded cycle
// does not certify this root.
fn from_only(function: &Function, value: EntityId, root: EntityId) -> bool {
    let mut work = vec![value];
    let mut seen = std::collections::BTreeSet::new();
    let mut founded = false;
    while let Some(value) = work.pop() {
        if value == root {
            founded = true;
            continue;
        }
        if !seen.insert(value) {
            continue;
        }
        let Some((target, index)) = function.blocks.iter().find_map(|block| {
            block
                .parameters
                .iter()
                .position(|id| *id == value)
                .map(|index| (block.id, index))
        }) else {
            return false;
        };
        let mut incoming = function
            .blocks
            .iter()
            .flat_map(|block| edges(function, block.id))
            .flatten()
            .filter(|edge| edge.target == target)
            .peekable();
        if incoming.peek().is_none() {
            return false;
        }
        work.extend(incoming.map(|edge| edge.arguments[index]));
    }
    founded
}

/// A source outside the idle provider is still borrowed by the owned child in
/// physical field 1. Unlike the original rejected loop-local source, its
/// lexical region covers entry, backedge and exhaustion.
#[test]
fn exact_shared_marker_slot_one_retires_the_last_real_loan_before_source() {
    const SOURCE: &str = r#"fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, flags: List<Int>) {
            val marker = 1
            val g: () -> Unit = { read(xs) }
            val f: move () -> Unit = move { val keep = marker
val ignored = g() }
            for (_ in flags) {}
            val used = f()
        }"#;
    use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};
    let near = SOURCE.replace("val used = f()", "val alias = f\nval used = alias()");
    for analyze in [UnitSource::analyze, UnitSource::analyze_rooted] {
        // A legal transfer is not covered by this bounded source-retention proof.
        let near = analyze("shared-marker-slot-one-near.ko", &near).unwrap();
        near.assert_frontend_clean();
        let named = near
            .ownership()
            .drops()
            .iter()
            .filter(|row| matches!(row.target(), UnitDropTarget::Named(_)))
            .map(|row| {
                (
                    row.point(),
                    near.sources().slice(row.value_origin()).unwrap(),
                )
            })
            .collect::<Vec<_>>();
        assert!(
            matches!(
                named.as_slice(),
                [
                    (UnitDropPoint::LoopExit(_), "xs"),
                    (UnitDropPoint::CallReturn(_), "alias")
                ]
            ),
            "{named:?}"
        );
        let unit = analyze("shared-marker-slot-one.ko", SOURCE);
        let unit = unit.unwrap();
        unit.assert_frontend_clean();
        use lang_frontend::ownership_checking::{
            UnitIterationCleanupAction as Action, UnitIterationExitKind as Exit,
        };
        let [provider] = unit.ownership().iterations() else {
            panic!("one actual sequential provider");
        };
        let [fallthrough, exhaustion] = provider.exits() else {
            panic!("real fallthrough and exhaustion");
        };
        assert_eq!(fallthrough.kind(), Exit::Fallthrough);
        assert_eq!(exhaustion.kind(), Exit::Exhaustion);
        assert!(exhaustion.actions().iter().any(|action| matches!(action,
            Action::EndSource(id) if *id == provider.descriptor().statement())));

        let (mut program, id) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap_or_else(|error| {
                panic!(
                    "{error:?} at {:?}",
                    error.span.map(|span| unit.sources().slice(span))
                )
            });
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module(id.module()).unwrap();
        let run = module.function(id).unwrap();
        let [EntityId::Value(xs), EntityId::Loan(flags)] = run.blocks[0].parameters.as_slice()
        else {
            panic!("actual two independent source parameters");
        };
        let constructors = run
            .instructions
            .iter()
            .filter(|op| matches!(op.operation, Operation::ClosureConstruct { .. }))
            .collect::<Vec<_>>();
        let [child, outer] = constructors.as_slice() else {
            panic!("exact child and enclosing owner");
        };
        let Operation::ClosureConstruct { captures, .. } = &child.operation else {
            unreachable!()
        };
        let [ClosureCaptureOperand::Shared(capture)] = captures.as_slice() else {
            panic!("child actually borrows");
        };
        let place = run
            .instructions
            .iter()
            .find_map(|op| match (&op.operation, op.results.as_slice()) {
                (
                    Operation::BorrowBegin {
                        place,
                        kind: crate::ssa::model::LoanKind::Shared,
                    },
                    [EntityId::Loan(loan)],
                ) if loan == capture => Some(*place),
                _ => None,
            })
            .expect("original capture loan, not provider loan");
        assert!(
            run.instructions
                .iter()
                .any(|op| op.results == [EntityId::Place(place)]
                    && matches!(op.operation,Operation::RootPlace{owner}if owner==*xs))
        );

        let Operation::ClosureConstruct {
            closure,
            thunk,
            captures,
        } = &outer.operation
        else {
            unreachable!()
        };
        let [
            ClosureCaptureOperand::Owned(marker),
            ClosureCaptureOperand::Owned(g),
        ] = captures.as_slice()
        else {
            panic!("actual ordered physical outer fields");
        };
        assert_eq!(child.results, [EntityId::Value(*g)]);
        let marker_ty = run.values[marker.index()].ty.semantic_type();
        assert_eq!(
            module.type_ownership(marker_ty),
            Some(crate::ssa::model::Ownership::Copyable)
        );
        let marker_literal = SOURCE.find("val marker = 1").unwrap() + "val marker = ".len();
        assert!(
            run.instructions
                .iter()
                .any(|op| op.results == [EntityId::Value(*marker)]
                    && matches!(
                        op.operation,
                        Operation::Constant(crate::ssa::model::ScalarConstant::Integer(1))
                    )
                    && op.origin.span().start() == marker_literal)
        );
        let Some(crate::ssa::model::SsaTypeKind::ConcreteClosure { environment, .. }) =
            module.type_kind(*closure)
        else {
            panic!("real outer layout");
        };
        let child_ty = run.values[g.index()].ty.semantic_type();
        assert_eq!(
            module.aggregate_fields(*environment),
            Some([marker_ty, child_ty].as_slice())
        );
        let body = module.function(*thunk).unwrap();
        let [EntityId::Loan(env)] = body.blocks[0].parameters.as_slice() else {
            panic!("readonly outer thunk");
        };
        let field = body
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
            .expect("g's actual field 1, not the copied marker");
        let view = body
            .instructions
            .iter()
            .find_map(|op| match (&op.operation, op.results.as_slice()) {
                (Operation::CallableViewOf { source }, [EntityId::Loan(view)])
                    if *source == field =>
                {
                    Some(*view)
                }
                _ => None,
            })
            .expect("view of the field 1 callable");
        assert!(body.instructions.iter().any(
            |op| matches!(op.operation,Operation::CallableInvokeView{view:actual,..}if actual==view)
                && unit.sources().slice(op.origin.span()) == Ok("g()")
        ));

        let [formed] = outer.results.as_slice() else {
            panic!("root owner result");
        };
        let call = run
            .instructions
            .iter()
            .find(|op| {
                matches!(op.operation, Operation::CallableInvoke { .. })
                    && unit.sources().slice(op.origin.span()) == Ok("f()")
            })
            .unwrap();
        let Operation::CallableInvoke { callable, .. } = call.operation else {
            unreachable!()
        };
        let header = run
            .blocks
            .iter()
            .find_map(|block| match &block.terminator.as_ref().unwrap().kind {
                TerminatorKind::Conditional {
                    when_true,
                    when_false,
                    ..
                } if reaches(run, when_true.target, block.id)
                    && reaches(run, when_false.target, call.block) =>
                {
                    Some((block.id, when_true, when_false))
                }
                _ => None,
            })
            .expect("actual normal idle provider backedge and exhaustion");
        let (header, again, exit) = header;
        assert!(reaches(run, outer.block, header) && !reaches(run, exit.target, outer.block));
        assert!(from_only(run, EntityId::Value(callable), *formed));
        // The real owner reaching the loop and the exit must be the same owner
        // even if a backend has folded a forwarding block.
        assert!(
            run.block(header)
                .unwrap()
                .parameters
                .iter()
                .any(|p| from_only(run, *p, *formed))
        );
        assert!(
            run.block(again.target)
                .unwrap()
                .parameters
                .iter()
                .any(|p| from_only(run, *p, *formed))
        );
        assert!(
            run.block(exit.target)
                .unwrap()
                .parameters
                .iter()
                .any(|p| from_only(run, *p, *formed))
        );
        let is_root_drop = |op: &Instruction| matches!(op.operation,Operation::Drop{owner}if from_only(run,EntityId::Value(owner),*formed));
        let is_xs_drop = |op: &Instruction| matches!(op.operation,Operation::Drop{owner}if from_only(run,EntityId::Value(owner),EntityId::Value(*xs)));
        let root = run
            .instructions
            .iter()
            .filter(|op| is_root_drop(op))
            .collect::<Vec<_>>();
        let xs_drops = run
            .instructions
            .iter()
            .filter(|op| is_xs_drop(op))
            .collect::<Vec<_>>();
        let ([root], [source]) = (root.as_slice(), xs_drops.as_slice()) else {
            panic!("one f and one original source retirement");
        };
        assert!(ordered(run, call, root) && ordered(run, root, source));
        assert!(
            !run.instructions.iter().any(
                |op| matches!(op.operation,Operation::Drop{owner}if owner==*g || owner==*marker)
            )
        );
        // Dropping f implicitly ends its transitive shared capture; a separate
        // early BorrowEnd must not be manufactured to make the source movable.
        assert!(
            !run.instructions
                .iter()
                .any(|op| matches!(op.operation,Operation::BorrowEnd{loan}
            if from_only(run,EntityId::Loan(loan),EntityId::Loan(*capture))))
        );
        assert_ne!(EntityId::Loan(*flags), EntityId::Loan(*capture));

        // Mutate only the placement of the actual original-source drop. The
        // active field1 dependency, not adjacency of arbitrary drops, must reject it.
        assert_eq!(root.block, source.block);
        let Operation::Drop {
            owner: borrowed_source,
        } = source.operation
        else {
            unreachable!();
        };
        let (block, root_id, source_id) = (root.block, root.id, source.id);
        let wrong_run = program
            .module_mut(id.module())
            .unwrap()
            .function_mut(id)
            .unwrap();
        let changed = &mut wrong_run.blocks[block.index()].instructions;
        let root_index = changed.iter().position(|i| *i == root_id).unwrap();
        let source_index = changed.iter().position(|i| *i == source_id).unwrap();
        changed.swap(root_index, source_index);
        let errors = crate::ssa::verify::verify_program(&program).unwrap_err();
        assert!(
            errors.errors.iter().any(|err| matches!(
                err.kind,
                crate::ssa::verify::VerifyErrorKind::OwnerLoanConflict { value } if value == borrowed_source
            )),
            "{errors:?}"
        );
    }
}
