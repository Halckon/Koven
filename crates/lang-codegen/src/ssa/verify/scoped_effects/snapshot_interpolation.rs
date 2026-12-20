//! Exact effect proof for the observed compiler-built scalar interpolation.
use super::*;
use crate::ssa::model::PlaceAccess;

pub(super) fn finite_interpolation(module: &Module, thunk: &Function, int: SsaTypeId) -> bool {
    if !single_unit_exit(thunk)
        || module.type_kind(int)
            != Some(&SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            })
    {
        return false;
    }
    let entry = &thunk.blocks[0];
    let [base @ EntityId::Loan(env_loan)] = entry.parameters.as_slice() else {
        return false;
    };
    let ty = |id| thunk.entity(id).map(|data| data.ty);
    let loan_ty = |target| EntityType::Loan {
        kind: LoanKind::Shared,
        target,
    };
    let Some(EntityType::Loan {
        kind: LoanKind::Shared,
        target: env,
    }) = ty(*base)
    else {
        return false;
    };
    if !matches!(module.type_kind(env), Some(SsaTypeKind::Aggregate { fields, .. }) if fields.as_slice() == [int])
    {
        return false;
    }
    let Ok(ids) = <&[_; 12]>::try_from(entry.instructions.as_slice()) else {
        return false;
    };
    let [
        Some(field),
        Some(read),
        Some(convert),
        Some(empty),
        Some(append),
        Some(drop_fragment),
        Some(root),
        Some(borrow),
        Some(print),
        Some(end_print),
        Some(drop_result),
        Some(end_field),
    ] = ids.map(|id| thunk.instruction(id))
    else {
        return false;
    };
    if thunk.instructions.len() != ids.len() {
        return false;
    }
    let [fl @ EntityId::Loan(field_loan)] = field.results.as_slice() else {
        return false;
    };
    let [sl @ EntityId::Value(scalar)] = read.results.as_slice() else {
        return false;
    };
    let [fv @ EntityId::Value(fragment)] = convert.results.as_slice() else {
        return false;
    };
    let [ev @ EntityId::Value(seed)] = empty.results.as_slice() else {
        return false;
    };
    let [av @ EntityId::Value(result)] = append.results.as_slice() else {
        return false;
    };
    let [rp @ EntityId::Place(place)] = root.results.as_slice() else {
        return false;
    };
    let [bl @ EntityId::Loan(print_loan)] = borrow.results.as_slice() else {
        return false;
    };
    let Some(EntityType::Value(string)) = ty(*fv) else {
        return false;
    };
    ty(*fl) == Some(loan_ty(int))
        && ty(*sl) == Some(EntityType::Value(int))
        && module.type_kind(string) == Some(&SsaTypeKind::StringOwner)
        && [*ev, *av]
            .into_iter()
            .all(|v| ty(v) == Some(EntityType::Value(string)))
        && ty(*rp) == Some(EntityType::Place(string))
        && ty(*bl) == Some(loan_ty(string))
        && matches!(field.operation, Operation::SharedFieldLoan { base, field: 0 } if base == *env_loan)
        && matches!(read.operation, Operation::Read { source: PlaceAccess::Loan(loan) } if loan == *field_loan)
        && matches!(convert.operation, Operation::StringFromScalar { scalar: input } if input == *scalar)
        && matches!(&empty.operation, Operation::StringLiteral { string: pool_type, bytes } if *pool_type == string && bytes.is_empty())
        && matches!(append.operation, Operation::StringAppend { owner, fragment: input } if owner == *seed && input == *fv)
        && matches!(drop_fragment.operation, Operation::Drop { owner } if owner == *fragment)
        && matches!(root.operation, Operation::RootPlace { owner } if owner == *result)
        && matches!(borrow.operation, Operation::BorrowBegin { place: input, kind: LoanKind::Shared } if input == *place)
        && matches!(print.operation, Operation::PrintString { value } if value == *print_loan)
        && matches!(end_print.operation, Operation::BorrowEnd { loan } if loan == *print_loan)
        && matches!(drop_result.operation, Operation::Drop { owner } if owner == *result)
        && matches!(end_field.operation, Operation::BorrowEnd { loan } if loan == *field_loan)
        && [drop_fragment, print, end_print, drop_result, end_field]
            .iter()
            .all(|inst| inst.results.is_empty())
}
