use super::*;
use crate::ssa::{
    model::{Definition, Edge, ScalarConstant, TerminatorKind},
    verify_ownership::edges,
};

#[test]
fn value_class_embedded_floating_enum_equality_compares_both_widths_and_nullable() {
    let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "embedded-floating-enum.ko",
        r#"enum class Reading { Sample(single: Float), Empty }
enum class Boxed<T> { Value(v: T), Empty }
value class Record(val reading: Reading, val wide: Boxed<Double>?)
fun same(left: Record, right: Record): Boolean = left == right
fun entry(): Unit { if (same(Record(Reading.Sample(0f), Boxed.Value(0.0)), Record(Reading.Empty, null))) { error("tag") } }
"#,
    );
    assert!(llvm.contains("fcmp oeq float"));
    assert!(llvm.contains("fcmp oeq double"));
}

#[test]
fn closed_generic_floating_enum_equality_compares_both_widths_with_ordered_equality() {
    let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "generic-floating-enum.ko",
        r#"enum class Sample<A, B> { Pair(single: A, wide: B), Empty }
fun same(left: Sample<Float, Double>, right: Sample<Float, Double>): Boolean = left == right
fun entry(): Unit { if (same(Sample.Pair(0f, 0.0), Sample.Empty)) { error("tag") } }
"#,
    );
    assert!(llvm.contains("fcmp oeq float"));
    assert!(llvm.contains("fcmp oeq double"));
}

#[test]
fn direct_floating_enum_equality_compares_both_widths_with_ordered_equality() {
    let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "floating-enum.ko",
        r#"enum class Reading { Sample(single: Float, wide: Double), Empty }
fun same(left: Reading, right: Reading): Boolean = left == right
fun entry(): Unit { if (same(Reading.Sample(0f, 0.0), Reading.Empty)) { error("tag") } }
"#,
    );
    assert!(llvm.contains("fcmp oeq float"));
    assert!(llvm.contains("fcmp oeq double"));
}

#[test]
fn copyable_enum_equality_reads_payloads_after_both_positive_tags() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "p/main.ko",
        r#"package p
value class Detail(val number: Long, val interval: LongRange)
enum class Part { Empty, Number(detail: Detail), Missing }
value class Key(val part: Part)
fun equivalent(left: Key, right: Key): Boolean = left == right
"#,
    );
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &file)];
    let (names_env, types_env) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &names_env, &types_env);
    let (program, entry) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types_env,
        &typed,
        &owned,
        declaration(&names, "p", "equivalent"),
    )
    .expect("Copyable tagged equality lowers");
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let payloads: Vec<_> = function
        .instructions
        .iter()
        .filter_map(|instruction| match instruction.operation {
            Operation::TaggedPayloadPlace { owner, variant } => {
                Some((instruction.block, owner, variant))
            }
            _ => None,
        })
        .collect();
    let [(left_block, left, 1), (right_block, right, 1)] = payloads.as_slice() else {
        panic!("only the two populated variant 1 payloads are read");
    };
    assert_eq!(left_block, right_block);
    assert_ne!(left, right);

    let positive_predecessor = |target| {
        let incoming: Vec<_> = function
            .blocks
            .iter()
            .flat_map(|block| {
                edges(&block.terminator.as_ref().unwrap().kind)
                    .into_iter()
                    .filter(move |edge| edge.target == target)
                    .map(move |_| block)
            })
            .collect();
        let [block] = incoming.as_slice() else {
            panic!("each active block has exactly one incoming edge");
        };
        let TerminatorKind::Conditional {
            condition,
            when_true,
            ..
        } = &block.terminator.as_ref().unwrap().kind
        else {
            panic!("a positive tag branch guards the payload");
        };
        assert_eq!(when_true.target, target);
        let definition = |value| {
            &function
                .instructions
                .iter()
                .find(|instruction| instruction.results == [EntityId::Value(value)])
                .unwrap()
                .operation
        };
        let Operation::Compare {
            operator: ComparisonOperator::Equal,
            left: tag,
            right: variant,
        } = definition(*condition)
        else {
            panic!("the condition compares a tag");
        };
        assert!(matches!(
            definition(*variant),
            Operation::Constant(ScalarConstant::Integer(1))
        ));
        let Operation::TaggedDiscriminant { owner } = definition(*tag) else {
            panic!("the tested tag belongs to one operand");
        };
        (block.id, when_true, *owner)
    };
    // Follow the exact SSA block argument instead of comparing per-block ValueIds.
    let incoming_owner = |edge: &Edge, owner| {
        let Definition::BlockParameter { block, index } =
            function.entity(EntityId::Value(owner)).unwrap().definition
        else {
            panic!("the guarded owner must be passed as a block parameter");
        };
        assert_eq!(edge.target, block);
        let EntityId::Value(source) = edge.arguments[index] else {
            panic!("the matching edge must pass the original owner value");
        };
        source
    };
    let (right_guard, right_edge, right_owner) = positive_predecessor(*right_block);
    let (_, left_edge, left_owner) = positive_predecessor(right_guard);
    assert_eq!(incoming_owner(right_edge, *right), right_owner);
    assert_eq!(
        incoming_owner(left_edge, incoming_owner(right_edge, *left)),
        left_owner
    );
    assert!(function.instructions.iter().any(|instruction| {
        matches!(instruction.operation, Operation::IntegerRangeEqual { .. })
    }));
    crate::llvm::render_verified_program(&program).expect("tagged equality LLVM verifies");
}
