use super::*;
use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
use lang_frontend::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    parser::{FunctionBody, FunctionForm, Item},
};

const ORIGINAL: &str = include_str!("../../../refine_subset_tests/named_class_borrow.rs");

fn source(selector: &str, original: &str, replacement: &str) -> String {
    let marker = format!("fn {selector}() {{");
    assert_eq!(ORIGINAL.matches(marker.as_str()).count(), 1);
    let raw = ORIGINAL
        .split_once(marker.as_str())
        .unwrap()
        .1
        .split_once("let source = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(raw.matches(original).count(), 1);
    let raw = raw.replace(original, replacement);
    format!("package p\n{}", raw.split_once("fun main").unwrap().0)
}

fn actual_rows(unit: &UnitSource) -> (Vec<UnitSymbolId>, usize, Vec<NamedPrefixOperand>) {
    let decl = unit.declaration("f", SymbolKind::Function);
    let record = &unit.names().names().index().declarations()[decl.index()];
    let typed = unit.types();
    let roots = typed
        .signatures()
        .declaration(decl)
        .unwrap()
        .callable()
        .unwrap()
        .parameters()
        .iter()
        .map(|p| p.symbol().unwrap())
        .collect::<Vec<_>>();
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
        panic!("actual f block")
    };
    let Statement::Block { elements } = ast.statements().get(*block).unwrap().payload() else {
        panic!("actual block")
    };
    let Statement::Expression { expression } = ast
        .statements()
        .get(*elements.last().unwrap())
        .unwrap()
        .payload()
    else {
        panic!("actual tail statement")
    };
    let Expression::Call { arguments, .. } = ast.expressions().get(*expression).unwrap().payload()
    else {
        panic!("actual tail call")
    };
    let call = typed
        .call(UnitExpressionId::new(record.source_unit(), *expression))
        .unwrap();
    let rows = call
        .arguments()
        .iter()
        .map(|row| {
            let operand = &arguments[row.argument_index()];
            let span = ast.expressions().get(operand.value).unwrap().span();
            assert!(operand.named_prefix.is_some());
            let [reference] = unit
                .names()
                .names()
                .references_at(record.source_unit(), span)
            else {
                panic!("one actual root reference")
            };
            let UnitReferenceTarget::Symbol(root) = reference.target() else {
                panic!("actual symbol")
            };
            NamedPrefixOperand {
                lexical: row.argument_index(),
                formal: row.parameter_index(),
                root: *root,
            }
        })
        .collect();
    (roots, elements.len(), rows)
}

#[test]
fn actual_r05_named_prefix_projection_rejects_wrong_roots_formals_and_adjacent_shapes() {
    for (selector, original, prefix, identity) in [
        (
            "ordinary_two_owned_class_arguments_keep_lexical_moves_and_formal_abi_separate",
            "sink(right = b, left = a)",
            r#"println("prefix"); sink(right = b, left = a)"#,
            r#"println("prefix"); sink(left = a, right = b)"#,
        ),
        (
            "ordinary_three_owned_class_arguments_normalize_lexical_moves_and_formal_abi",
            "sink(right = c, left = a, middle = b)",
            r#"println("prefix"); sink(right = c, left = a, middle = b)"#,
            r#"println("prefix"); sink(left = a, middle = b, right = c)"#,
        ),
    ] {
        for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
            let src = source(selector, original, prefix);
            let unit = analyze("p/main.ko", &src).unwrap();
            unit.assert_frontend_clean();
            let (roots, statements, rows) = actual_rows(&unit);
            assert!(exact_literal_prefix_arity(roots.len(), statements));
            assert!(exact_named_prefix_operands(&roots, &rows));
            let mut reordered = rows.clone();
            reordered.reverse();
            assert!(exact_named_prefix_operands(&roots, &reordered));
            let mut wrong = rows.clone();
            wrong[0].root = wrong[1].root;
            assert!(!exact_named_prefix_operands(&roots, &wrong));
            let mut wrong = rows.clone();
            wrong[0].formal = wrong[1].formal;
            assert!(!exact_named_prefix_operands(&roots, &wrong));
            let mut wrong = rows.clone();
            wrong[0].lexical = wrong[1].lexical;
            assert!(!exact_named_prefix_operands(&roots, &wrong));
            assert!(!exact_named_prefix_operands(
                &roots,
                &rows[..rows.len() - 1]
            ));
            let mut wrong = rows.clone();
            wrong.push(rows[0]);
            assert!(!exact_named_prefix_operands(&roots, &wrong));
            // Actual legal adjacent forms: reject this narrow admission's
            // exact statement-count or mapping proof, not all routes.
            let twice = src.replace(
                r#"println("prefix");"#,
                r#"println("prefix"); println("second");"#,
            );
            let neighbor = analyze("p/main.ko", &twice).unwrap();
            neighbor.assert_frontend_clean();
            let (roots, n, rows) = actual_rows(&neighbor);
            assert_eq!(n, 3);
            assert!(!exact_literal_prefix_arity(roots.len(), n));
            assert!(exact_named_prefix_operands(&roots, &rows));
            let same_order = source(selector, original, identity);
            let neighbor = analyze("p/main.ko", &same_order).unwrap();
            neighbor.assert_frontend_clean();
            let (roots, n, rows) = actual_rows(&neighbor);
            assert!(exact_literal_prefix_arity(roots.len(), n));
            assert!(!exact_named_prefix_operands(&roots, &rows));
        }
    }
}
