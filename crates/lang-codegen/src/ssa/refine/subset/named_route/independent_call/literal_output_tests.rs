use super::*;
use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
use lang_frontend::{name_resolution::SymbolKind, type_checking::UnitExpressionId};

#[test]
fn actual_literal_output_drop_rejects_wrong_identity_point_origin_and_conditional() {
    let src = r#"class Node(val n: Int)
fun through(own n: Node): Node = n
fun f(own n: Node): Node { println("between"); return through(n) }"#;
    let unit = UnitSource::analyze("literal-output-negative.ko", src).unwrap();
    unit.assert_frontend_clean();
    let decl = unit.declaration("f", SymbolKind::Function);
    let span = unit.declaration_span(decl);
    let source = unit.names().names().index().declarations()[decl.index()].source_unit();
    let expression = |text| {
        let [id] = unit
            .parsed()
            .ast()
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                (node.span().start() >= span.start()
                    && node.span().end() <= span.end()
                    && unit.sources().slice(node.span()) == Ok(text))
                .then_some(id)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual literal expression")
        };
        UnitExpressionId::new(source, id)
    };
    let literal = expression(r#""between""#);
    let call = expression(r#"println("between")"#);
    let wrong = expression("through(n)");
    let origin = unit
        .parsed()
        .ast()
        .expressions()
        .get(literal.expression())
        .unwrap()
        .span();
    let point = UnitDropPoint::CallReturn(call);
    let [row] = unit
        .ownership()
        .drops()
        .iter()
        .filter(|r| r.point() == point)
        .collect::<Vec<_>>()[..]
    else {
        panic!("sole actual temporary drop")
    };
    let actual = LiteralOutputDrop::from(row);
    assert!(exact_literal_output_drop(actual, point, literal, origin));
    for changed in [
        LiteralOutputDrop {
            point: UnitDropPoint::CallReturn(wrong),
            ..actual
        },
        LiteralOutputDrop {
            target: UnitDropTarget::Temporary(wrong),
            ..actual
        },
        LiteralOutputDrop {
            origin: span,
            ..actual
        },
        LiteralOutputDrop {
            conditional: true,
            ..actual
        },
    ] {
        assert!(!exact_literal_output_drop(changed, point, literal, origin));
    }
}
