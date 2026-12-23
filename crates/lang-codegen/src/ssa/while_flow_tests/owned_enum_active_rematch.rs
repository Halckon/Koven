use super::verify_program;
use crate::{
    native_tests::boxed_enum_tests::unit_source::UnitSource,
    ssa::{
        model::{EntityId, Operation},
        refine::observe_routing,
    },
};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::Expression,
    type_checking::{UnitExpressionId, UnitTypeKind},
};

#[test]
fn retained_owned_enum_case_rematch_uses_declared_root_and_ends_payload_loans() {
    const CLI_CASE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/project_cli/enum_case_borrow.rs"
    ));
    let fixture = CLI_CASE
        .split_once("fn owned_active_enum_interpolation_borrows_each_payload_and_retains_owner() {")
        .unwrap()
        .1;
    let authored = |declaration: &str| {
        fixture
            .split_once(declaration)
            .unwrap()
            .1
            .split_once("\"#;")
            .unwrap()
            .0
    };
    let types = authored("const TYPES: &str = r#\"");
    let main = authored("const MAIN: &str = r#\"");
    let text = format!("{types}\n{main}");
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("enum-rematch.ko", &text)
        } else {
            UnitSource::analyze("enum-rematch.ko", &text)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let [source] = unit.names().names().index().source_units() else {
            panic!("one original source")
        };
        let mut subjects = unit
            .parsed()
            .ast()
            .expressions()
            .iter()
            .filter_map(|(_, node)| {
                let Expression::When {
                    subject: Some(subject),
                    ..
                } = node.payload()
                else {
                    return None;
                };
                let subject = *subject;
                let span = unit
                    .parsed()
                    .ast()
                    .expressions()
                    .get(subject)
                    .unwrap()
                    .span();
                assert_eq!(unit.sources().slice(span), Ok("m"));
                Some((span.start(), UnitExpressionId::new(source.id(), subject)))
            })
            .collect::<Vec<_>>();
        subjects.sort_by_key(|(start, _)| *start);
        let [(_, first), (_, second)] = subjects.as_slice() else {
            panic!("two authored matches")
        };
        let typed = unit.types();
        let first = typed.expression_type(*first).unwrap();
        let second = typed.expression_type(*second).unwrap();
        let Some(UnitTypeKind::EnumCase { root, .. }) = typed.types().get(second) else {
            panic!("the second stable subject carries the surviving case fact: {second:?}")
        };
        assert_eq!(*root, first);
        let [named] = unit
            .ownership()
            .drops()
            .iter()
            .filter(|row| matches!(row.target(), UnitDropTarget::Named(_)))
            .collect::<Vec<_>>()[..]
        else {
            panic!("the original owner's only normal drop")
        };
        let UnitDropTarget::Named(symbol) = named.target() else {
            unreachable!()
        };
        assert_eq!(typed.symbol_type(symbol), Some(first));
        assert!(
            unit.ownership()
                .formed_owned_locals()
                .binary_search(&symbol)
                .is_ok()
        );
        assert!(matches!(named.point(), UnitDropPoint::CallReturn(_)));
        let entry = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(entry));
        let (program, entry) = lowered.expect("same formed enum owner may be rematched");
        verify_program(&program).unwrap();
        let function = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        assert!(
            !function
                .instructions
                .iter()
                .any(|i| matches!(i.operation, Operation::TaggedTake { .. }))
        );
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|i| matches!(
                    i.operation,
                    Operation::StringAppend {
                        fragment: EntityId::Loan(_),
                        ..
                    }
                ))
                .count(),
            3
        );
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|i| matches!(i.operation, Operation::Drop { .. })
                    && i.origin.span() == named.value_origin())
                .count(),
            1
        );
    }
}
