use super::*;

#[test]
fn enum_valued_field_preserves_the_tagged_value_on_all_read_paths() {
    use crate::ssa::unit_lower_test_support as support;
    use lang_frontend::{name_resolution::SourceUnitInput, type_checking::standard_environments};

    let mut sources = SourceMap::new();
    let (app_id, app) = support::parsed(
        &mut sources,
        "app.ko",
        r#"package app
enum class Item { Found(number: Long), Empty }
value class Reading(val old: Int, val item: Item)
value class OwnedReading(val label: String, val item: Item)
fun borrowed(reading: Reading): Item = reading.item
fun owned(own reading: Reading): Item = reading.item
fun exclusive(inout reading: OwnedReading): Item = reading.item
fun main(): Unit {
    val reading = Reading(7, Item.Found(4294967297L))
    val left = borrowed(reading)
    val right = owned(reading)
    var wrapper = OwnedReading("kept", Item.Empty)
    val third = exclusive(&wrapper)
}
"#,
    );
    let inputs = [SourceUnitInput::new("app", "app/Main.ko", app_id, &app)];
    let (environment, types) = standard_environments();
    let (names, typed, owned) = support::analyze(&sources, &inputs, &environment, &types);
    let (program, entry) = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types,
        &typed,
        &owned,
        support::declaration(&names, "app", "main"),
    )
    .unwrap();
    let module = program.module(entry.module()).unwrap();
    for name in ["borrowed", "exclusive", "owned"] {
        let declaration = support::declaration(&names, "app", name);
        let item = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|item| item.id() == declaration)
            .unwrap();
        let span = app.ast().items().get(item.root()).unwrap().span();
        let function = module
            .functions
            .iter()
            .find(|function| function.origin.span() == span)
            .unwrap();
        let [ty] = function.return_types.as_slice() else {
            panic!("one complete returned enum value");
        };
        assert!(matches!(
            module.type_kind(*ty),
            Some(SsaTypeKind::TaggedUnion {
                ownership: Ownership::Copyable,
                ..
            })
        ));
        if name != "owned" {
            let field = function
                .instructions
                .iter()
                .position(|op| matches!(op.operation, Operation::SharedFieldLoan { field: 1, .. }))
                .expect("shared loan of the declared enum field");
            let [EntityId::Loan(loan)] = function.instructions[field].results.as_slice() else {
                panic!("one field loan");
            };
            let read = &function.instructions[field + 1];
            assert_eq!(
                read.operation,
                Operation::Read {
                    source: crate::ssa::model::PlaceAccess::Loan(*loan)
                }
            );
            assert_eq!(
                function.entity(read.results[0]).unwrap().ty,
                EntityType::Value(*ty)
            );
            assert_eq!(
                function.instructions[field + 2].operation,
                Operation::BorrowEnd { loan: *loan }
            );
            if name == "exclusive" {
                let projection = &function.instructions[field];
                let Operation::SharedFieldLoan { base, .. } = projection.operation else {
                    panic!("field borrows the shared reborrow");
                };
                let reborrow = &function.instructions[field - 1];
                assert!(matches!(
                    reborrow.operation,
                    Operation::SharedReborrow { .. }
                ));
                assert_eq!(reborrow.results, [EntityId::Loan(base)]);
                assert_eq!(
                    function.instructions[field + 3].operation,
                    Operation::BorrowEnd { loan: base }
                );
            }
        } else {
            let field = function
                .instructions
                .iter()
                .find(|op| matches!(op.operation, Operation::AggregateProject { field: 1, .. }))
                .expect("direct projection of the declared enum field");
            assert_eq!(
                function.entity(field.results[0]).unwrap().ty,
                EntityType::Value(*ty)
            );
        }
    }
    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
}
