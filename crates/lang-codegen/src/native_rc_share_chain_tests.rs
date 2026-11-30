//! Source-level regression for independent temporary Rc handles.
use super::boxed_enum_tests::{
    assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
};
use crate::ssa::model::{EntityId, Operation};
use lang_frontend::name_resolution::SymbolKind;

#[test]
fn factory_share_chain_retires_each_temporary_after_its_own_retain() {
    let source = r#"
fun make(): Rc<Int> { println("made"); return Rc(37) }
fun entry(): Unit {
    val result = make().share().share()
    if (result.value == 37) { println("37") } else { println("wrong") }
}
"#;
    let analysis = UnitSource::analyze("rc-share-chain.ko", source).expect("valid Unit source");
    analysis.assert_frontend_clean();
    let (program, entry) = analysis
        .lower_entry(analysis.declaration("entry", SymbolKind::Function))
        .expect("temporary Rc sharing must lower to verified SSA");
    let function = program.modules[entry.module().index()]
        .function(entry)
        .expect("entry function");

    let retains: Vec<_> = function
        .instructions
        .iter()
        .enumerate()
        .filter_map(|(index, instruction)| match &instruction.operation {
            Operation::SharedRetain { owner } => Some((index, *owner, instruction)),
            _ => None,
        })
        .collect();
    let [
        (first_index, EntityId::Value(initial), first),
        (second_index, EntityId::Value(middle), second),
    ] = retains.as_slice()
    else {
        panic!("expected exactly two retains of owned values, got {retains:?}");
    };
    assert_ne!(initial, middle);
    assert_eq!(first.results.as_slice(), &[EntityId::Value(*middle)]);
    let [EntityId::Value(final_owner)] = second.results.as_slice() else {
        panic!("second retain must produce one owned result");
    };
    assert_ne!(initial, final_owner);
    assert_ne!(middle, final_owner);

    let releases = |owner| {
        let rows: Vec<_> = function
            .instructions
            .iter()
            .enumerate()
            .filter(|(_, instruction)| instruction.operation == Operation::Drop { owner })
            .collect();
        assert_eq!(rows.len(), 1, "each temporary owner must retire once");
        rows[0]
    };
    let (first_drop_index, first_drop) = releases(*initial);
    let (second_drop_index, second_drop) = releases(*middle);
    assert_eq!(first.block, first_drop.block);
    assert_eq!(first.block, second.block);
    assert_eq!(second.block, second_drop.block);
    assert!(*first_index < first_drop_index);
    assert!(first_drop_index < *second_index);
    assert!(*second_index < second_drop_index);

    // The two retains share one allocation. A single factory invocation and a
    // printed payload show that the last handle still reads the original value.
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations_in_order(&llvm, &[0]);
    assert_success(&output, b"made\n37\n");
}
