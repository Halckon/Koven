//! The lexical descriptor keeps both genuine returned source loans live.
use super::*;

#[cfg(target_os = "macos")]
pub(super) mod native;

const CORE: &str = "
fun first(source: List<Int>): borrow List<Int> from source = source
fun second(source: List<Int>): borrow List<Int> from source = source
fun observe(view: View<Int>) { val n = view.size }
fun consume(own source: List<Int>) {}
fun main() {
    val xs = listOf(7, 9)
    borrow val part = take(second(first(xs)), 1)
    observe(part)
    consume(xs)
}";

#[test]
fn nested_shared_list_range_binding_keeps_both_borrow_calls_until_owner_delivery() {
    let rooted = format!("package app\nimport koven.algorithms.take\n{CORE}");
    for (mut program, entry) in [memory_unit_with_entry(CORE), unit_with_entry(&rooted)] {
        let module = program.module(entry.module()).unwrap();
        let main = module.function(entry).unwrap();
        let borrowed = main
            .instructions
            .iter()
            .filter_map(|i| match (&i.operation, &i.results[..]) {
                (
                    Operation::BorrowCall {
                        callee,
                        arguments,
                        source,
                    },
                    [EntityId::Loan(result)],
                ) => Some((i.id, *callee, arguments.as_slice(), *source, *result)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [
            (first_op, first_callee, first_args, root_loan, first),
            (second_op, second_callee, second_args, upstream, second),
        ] = borrowed.as_slice()
        else {
            panic!("exact two ordinary BorrowCalls: {borrowed:?}");
        };
        assert_ne!(first_callee, second_callee);
        assert_eq!(*first_args, [EntityId::Loan(*root_loan)]);
        assert_eq!(
            (*upstream, *second_args),
            (*first, &[EntityId::Loan(*first)][..])
        );
        assert_ne!(first, second);

        let one = |predicate: &dyn Fn(&Operation) -> bool| {
            let mut found = main.instructions.iter().filter(|i| predicate(&i.operation));
            let result = found.next().expect("actual SSA operation");
            assert!(found.next().is_none());
            result
        };
        let root_begin = main
            .instructions
            .iter()
            .find(|i| i.results == [EntityId::Loan(*root_loan)])
            .unwrap();
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = root_begin.operation
        else {
            panic!("ordinary shared loan begins at the owned List place")
        };
        let owner = main
            .instructions
            .iter()
            .find_map(|i| match i.operation {
                Operation::RootPlace { owner } if i.results == [EntityId::Place(place)] => {
                    Some(owner)
                }
                _ => None,
            })
            .unwrap();
        let range =
            one(&|op| matches!(op, Operation::RangeCall { source, .. } if source == second));
        let [EntityId::Value(view), EntityId::Loan(protecting)] = range.results.as_slice() else {
            panic!("real descriptor and protecting loan");
        };
        let place = one(&|op| matches!(op, Operation::RootPlace {owner} if owner == view));
        let [EntityId::Place(metadata)] = place.results.as_slice() else {
            panic!("metadata place")
        };
        let meta_loan = one(
            &|op| matches!(op, Operation::BorrowBegin {place, kind: LoanKind::Shared} if place == metadata),
        );
        let [borrowed_metadata] = meta_loan.results.as_slice() else {
            panic!("metadata loan")
        };
        let observe = one(
            &|op| matches!(op, Operation::DirectCall {arguments, ..} if arguments == &[*borrowed_metadata]),
        );
        let end = one(
            &|op| matches!(op, Operation::RangeEnd { view: actual, source } if actual == view && source == protecting),
        );
        let borrow_end =
            |loan| one(&|op| matches!(op, Operation::BorrowEnd {loan: actual} if *actual == loan));
        let second_end = borrow_end(*second);
        let consumed = one(
            &|op| matches!(op, Operation::DirectCall { arguments, .. } if arguments == &[EntityId::Value(owner)]),
        );
        let ordered = [
            root_begin.id,
            *first_op,
            *second_op,
            range.id,
            observe.id,
            end.id,
            second_end.id,
            borrow_end(*first).id,
            borrow_end(*root_loan).id,
            consumed.id,
        ];
        let block = main.block(end.block).unwrap();
        let positions = ordered.map(|id| {
            block
                .instructions
                .iter()
                .position(|actual| *actual == id)
                .unwrap()
        });
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));

        // Move only retirement of the exact upstream loan ahead of its live
        // protecting child. Do not render the defective model.
        let (early, late) = (end.id.index(), second_end.id.index());
        let main = program
            .module_mut(entry.module())
            .unwrap()
            .function_mut(entry)
            .unwrap();
        let old = main.instructions[early].operation.clone();
        main.instructions[early].operation = main.instructions[late].operation.clone();
        main.instructions[late].operation = old;
        assert!(verify_program(&program).is_err());
    }
}
