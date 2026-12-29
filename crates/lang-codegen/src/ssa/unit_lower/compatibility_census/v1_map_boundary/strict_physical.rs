//! Strict physical original Map key/root/lexical result identity.
use crate::ssa::model::{EntityId, Function, LoanId, LoanKind, Operation, Origin, ValueId};
use lang_frontend::source::Span;

#[allow(clippy::too_many_arguments)]
pub(super) fn verify(
    function: &Function,
    call_span: Span,
    receiver_span: Span,
    key_span: Span,
    owner_span: Span,
    row_print_span: Span,
    later_print: Option<(Span, Span, Span)>,
    direct: bool,
) {
    let instructions = &function.instructions;
    let producer = |id: EntityId| {
        let [(at, row)] = instructions
            .iter()
            .enumerate()
            .filter(|(_, row)| row.results.as_slice() == [id])
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual producer {id:?}")
        };
        (at, row)
    };
    let end = |loan: LoanId| {
        let [(at, _)] = instructions
            .iter()
            .enumerate()
            .filter(|(_, row)| row.operation == Operation::BorrowEnd { loan })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual End of {loan:?}")
        };
        at
    };
    let root = |loan: LoanId| {
        let (begin_at, begin) = producer(EntityId::Loan(loan));
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = begin.operation
        else {
            panic!("actual shared root loan")
        };
        let (place_at, place) = producer(EntityId::Place(place));
        let Operation::RootPlace { owner } = place.operation else {
            panic!("actual owner RootPlace")
        };
        assert!(place_at < begin_at);
        (begin_at, owner, begin.origin.span())
    };
    let drop_at = |owner: ValueId| {
        let [(at, _)] = instructions
            .iter()
            .enumerate()
            .filter(|(_, row)| row.operation == Operation::Drop { owner })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual owner Drop {owner:?}")
        };
        at
    };
    let print_at = |span: Span| {
        let [(at, row)] = instructions
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                row.origin == Origin::Source(span)
                    && matches!(row.operation, Operation::PrintString { .. })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored print {span:?}")
        };
        let Operation::PrintString { value } = row.operation else {
            unreachable!()
        };
        (at, value)
    };
    let [(lookup_at, lookup)] = instructions
        .iter()
        .enumerate()
        .filter(|(_, row)| matches!(row.operation, Operation::MapRequireValue { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual Map.requireValue")
    };
    let Operation::MapRequireValue {
        source: map_loan,
        key: EntityId::Loan(key_loan),
    } = lookup.operation
    else {
        panic!("actual shared key borrow")
    };
    assert!(
        matches!(lookup.origin,Origin::Source(span) if span.source_id()==call_span.source_id()
        && span.start()<=call_span.start() && span.end()>=call_span.end())
    );
    let [EntityId::Loan(result)] = lookup.results.as_slice() else {
        panic!("actual lexical map result")
    };
    // The key borrows only its own field place: no loan covers the whole owner,
    // so sibling fields stay writable for the duration of the key borrow.
    let (key_at, key_begin) = producer(EntityId::Loan(key_loan));
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = key_begin.operation
    else {
        panic!("actual direct key field loan")
    };
    let (field_at, field) = producer(EntityId::Place(place));
    let Operation::FieldPlace { base, field: 0 } = field.operation else {
        panic!("actual concrete key field place")
    };
    if direct {
        assert_eq!(key_begin.origin, Origin::Source(key_span));
        assert_eq!(field.origin, Origin::Source(key_span));
    }
    let (key_root_at, key_root) = producer(EntityId::Place(base));
    let Operation::HeapPayloadPlace { owner: key_owner } = key_root.operation else {
        panic!("actual key owner payload place")
    };
    let (key_owner_at, allocation) = producer(EntityId::Value(key_owner));
    assert!(matches!(
        allocation.operation,
        Operation::HeapAllocate { .. }
    ));
    assert_eq!(allocation.origin, Origin::Source(owner_span));
    assert!(
        key_owner_at < key_root_at
            && key_root_at < field_at
            && field_at < key_at
            && key_at < lookup_at
    );
    let (map_at, map_owner, map_span) = root(map_loan);
    assert_eq!(map_span, receiver_span);
    assert_ne!(map_owner, key_owner);
    assert!(map_at < lookup_at);
    let key_end = end(key_loan);
    assert!(lookup_at < key_end);
    let a_drop = drop_at(key_owner);
    let (row_at, row_loan) = print_at(row_print_span);
    let (row_field_at, row_field) = producer(EntityId::Loan(row_loan));
    assert_eq!(
        row_field.operation,
        Operation::SharedHeapFieldLoan {
            base: *result,
            field: 0
        }
    );
    let row_end = end(row_loan);
    let result_end = end(*result);
    let map_end = end(map_loan);
    assert!(
        key_end < row_field_at
            && row_field_at < row_at
            && row_at < row_end
            && row_end < result_end
            && result_end < map_end
            && map_end < drop_at(map_owner)
    );
    if let Some((later_print_span, later_base_span, later_field_span)) = later_print {
        let (later_at, later_loan) = print_at(later_print_span);
        // The ordinary subsequent println(a.next) reads a named, unborrowed
        // owner through its own concrete payload place, not through the
        // already ended Map-key borrow.
        let (later_begin_at, later_begin) = producer(EntityId::Loan(later_loan));
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = later_begin.operation
        else {
            panic!("actual later direct Shared field loan")
        };
        assert_eq!(later_begin.origin, Origin::Source(later_field_span));
        let (later_field_at, later_field) = producer(EntityId::Place(place));
        let Operation::FieldPlace { base, field: 0 } = later_field.operation else {
            panic!("actual later concrete field place")
        };
        assert_eq!(later_field.origin, Origin::Source(later_field_span));
        let (later_root_at, later_root) = producer(EntityId::Place(base));
        assert_eq!(
            later_root.operation,
            Operation::HeapPayloadPlace { owner: key_owner }
        );
        assert_eq!(later_root.origin, Origin::Source(later_base_span));
        assert!(
            key_end < row_at
                && row_at < later_root_at
                && later_root_at < later_field_at
                && later_field_at < later_begin_at
                && later_begin_at < later_at
                && later_at < end(later_loan)
                && end(later_loan) < a_drop
        );
    } else {
        assert!(key_end < a_drop && a_drop < row_field_at);
    }
}
