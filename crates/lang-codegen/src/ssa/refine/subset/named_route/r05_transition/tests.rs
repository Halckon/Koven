use super::*;
use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
use lang_frontend::{
    name_resolution::SymbolKind,
    parser::{FunctionBody, FunctionForm},
};

const ORIGINAL: &str = include_str!("../../../../refine_subset_tests/named_class_borrow.rs");

fn actual_calls(
    unit: &UnitSource,
) -> (
    Vec<StatementId>,
    Vec<(
        UnitExpressionId,
        lang_frontend::name_resolution::DeclarationId,
    )>,
) {
    let decl = unit.declaration("f", SymbolKind::Function);
    let record = &unit.names().names().index().declarations()[decl.index()];
    let ast = unit.parsed().ast();
    let Item::Function {
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(block),
                ..
            },
        ..
    } = ast.items().get(record.root()).unwrap().payload()
    else {
        panic!("actual f body")
    };
    let Statement::Block { elements } = ast.statements().get(*block).unwrap().payload() else {
        panic!("actual block")
    };
    let calls = elements[..2]
        .iter()
        .map(|statement| {
            let Statement::Expression { expression } =
                ast.statements().get(*statement).unwrap().payload()
            else {
                panic!("actual call statement")
            };
            let id = UnitExpressionId::new(record.source_unit(), *expression);
            let descriptor = unit.types().call(id).unwrap();
            let UnitCallTarget::Declaration(target) = descriptor.target() else {
                panic!("actual declaration target")
            };
            let [formal] = descriptor.arguments() else {
                panic!("actual one borrowed formal")
            };
            assert_eq!(formal.mode(), ParameterMode::Borrow);
            (id, target)
        })
        .collect();
    (elements.clone(), calls)
}

#[test]
fn actual_r05_repeated_borrow_rejects_duplicate_calls_distinct_targets_and_extra_statements() {
    let selector =
        "fn ordinary_named_class_short_borrow_then_move_preserves_the_same_actual_owner() {";
    assert_eq!(ORIGINAL.matches(selector).count(), 1);
    let raw = ORIGINAL
        .split_once(selector)
        .unwrap()
        .1
        .split_once("let source = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(raw.matches("inspect(n); sink(n)").count(), 1);
    let raw = raw.replace("inspect(n); sink(n)", "inspect(n); inspect(n); sink(n)");
    let raw = raw.split_once("fun main").unwrap().0;
    let source = format!("package p\n{raw}");
    assert_eq!(source.len(), 190);
    for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
        let unit = analyze("p/main.ko", &source).unwrap();
        unit.assert_frontend_clean();
        let (statements, calls) = actual_calls(&unit);
        assert!(exact_repeated_r05_statements(&statements).is_some());
        assert!(exact_repeated_r05_calls(calls[0], calls[1]));
        // A duplicate source-qualified record cannot prove a second loan.
        assert!(!exact_repeated_r05_calls(calls[0], calls[0]));
        let three = source.replace(
            "inspect(n); inspect(n); sink(n)",
            "inspect(n); inspect(n); inspect(n); sink(n)",
        );
        let triple = analyze("p/main.ko", &three).unwrap();
        triple.assert_frontend_clean();
        let (statements, calls) = actual_calls(&triple);
        assert_eq!(statements.len(), 4);
        assert!(exact_repeated_r05_calls(calls[0], calls[1]));
        assert!(exact_repeated_r05_statements(&statements).is_none());
        let different = format!(
            "package p\n{}",
            raw.replace(
                "class Node(val n: Int)",
                "class Node(val n: Int)\nfun inspectOther(n: Node): Unit {}"
            )
            .replace(
                "inspect(n); inspect(n); sink(n)",
                "inspect(n); inspectOther(n); sink(n)"
            )
        );
        let distinct = analyze("p/main.ko", &different).unwrap();
        distinct.assert_frontend_clean();
        let (statements, calls) = actual_calls(&distinct);
        assert!(exact_repeated_r05_statements(&statements).is_some());
        assert!(!exact_repeated_r05_calls(calls[0], calls[1]));
        // The existing ownership language diagnostic remains authoritative:
        // an already moved owner cannot acquire the next short loan.
        let moved = source.replace(
            "inspect(n); inspect(n); sink(n)",
            "inspect(n); sink(n); inspect(n)",
        );
        let Err(rejected) = analyze("p/main.ko", &moved) else {
            panic!("moved owner remains unavailable")
        };
        assert!(
            rejected
                .report
                .diagnostics
                .iter()
                .any(|(_, d)| d.code().to_string() == "L0131")
        );
    }
}
