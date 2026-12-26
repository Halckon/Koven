//! Physical Shared scalar input evidence for the authored shadowed-local test.
use crate::ssa::{
    model::{
        BlockId, EntityId, EntityType, Function, LoanKind, Module, Operation, Origin, PlaceAccess,
        ScalarConstant, SsaTypeKind,
    },
    refine_subset_tests::from_same_producer,
};
use lang_frontend::source::Span;

pub(super) fn shared_int_input(module: &Module, function: &Function) -> EntityId {
    let [input @ EntityId::Loan(_)] = function
        .block(function.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("actual one-component Borrow Int formal ABI")
    };
    let EntityType::Loan {
        kind: LoanKind::Shared,
        target,
    } = function.entity(*input).unwrap().ty
    else {
        panic!("actual Shared Int formal")
    };
    assert_eq!(
        module.type_kind(target),
        Some(&SsaTypeKind::Integer {
            bits: 32,
            signed: true
        })
    );
    *input
}

/// Resolve the real Add operand to a Read of the exact incoming Shared loan.
/// An earlier already-authenticated source read may be reused, but not a
/// same-type scalar, unrelated read, alternate loan, or literal.
pub(super) fn exact_input_read(
    function: &Function,
    actual: EntityId,
    input: EntityId,
    span: Span,
    previous: &[EntityId],
) -> EntityId {
    let reads = function
        .instructions
        .iter()
        .filter_map(|row| {
            let Operation::Read {
                source: PlaceAccess::Loan(loan),
            } = row.operation
            else {
                return None;
            };
            let [result @ EntityId::Value(_)] = row.results.as_slice() else {
                return None;
            };
            ((row.origin == Origin::Source(span) || previous.contains(result))
                && from_same_producer(function, EntityId::Loan(loan), input)
                && from_same_producer(function, actual, *result))
            .then_some(*result)
        })
        .collect::<Vec<_>>();
    let [read] = reads.as_slice() else {
        panic!("one authenticated actual Shared scalar read for {span:?}: {reads:?}")
    };
    *read
}

pub(super) fn log_scalar_ir(rooted: bool, function: &Function) {
    println!(
        "live-held rooted={rooted} actual scalar gates and producers={:?}",
        function
            .instructions
            .iter()
            .filter(|row| matches!(
                row.operation,
                Operation::Read { .. }
                    | Operation::CheckedArithmetic { .. }
                    | Operation::Constant(ScalarConstant::Integer(_))
            ))
            .collect::<Vec<_>>()
    );
    println!(
        "live-held rooted={rooted} actual scalar CFG={:?}",
        function
            .blocks
            .iter()
            .map(|block| (block.id, &block.parameters, &block.terminator))
            .collect::<Vec<_>>()
    );
}

/// A normal sequential provider materializes step 1 in the same preheader
/// and at the same source origin as length/initial cursor. The real latch Add
/// may receive it via live block-parameter columns, including both inner
/// branch edges and the loop backedge. A direct instruction result is not
/// necessary, but every incoming path must have this one concrete root.
pub(super) fn verify_provider_step(
    function: &Function,
    preheader: BlockId,
    provider_origin: &Origin,
    actual_rhs: EntityId,
) {
    let [step] = function
        .instructions
        .iter()
        .filter(|row| {
            row.block == preheader
                && &row.origin == provider_origin
                && row.operation == Operation::Constant(ScalarConstant::Integer(1))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique source-bound actual provider step at {provider_origin:?}")
    };
    let [seed @ EntityId::Value(_)] = step.results.as_slice() else {
        panic!("actual provider step scalar")
    };
    println!(
        "live-held actual provider step RHS={actual_rhs:?}, preheader root={seed:?}/{provider_origin:?}"
    );
    assert_eq!(
        function.entity(actual_rhs).unwrap().ty,
        function.entity(*seed).unwrap().ty
    );
    assert!(
        from_same_producer(function, actual_rhs, *seed),
        "actual latch RHS must derive only from this provider step"
    );
}
