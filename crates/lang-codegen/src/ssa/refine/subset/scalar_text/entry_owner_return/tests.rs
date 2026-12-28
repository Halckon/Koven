//! Negative checks consume real Unit facts, then mutate only a private projection.
use super::*;
use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
use lang_frontend::source::SourceMap;

mod fixture {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/ssa/unit_lower/compatibility_census/r04_source.rs"
    ));
}
use fixture::Kind;

fn source_formals(
    unit: &UnitSource,
) -> (Vec<Formal>, Vec<ParameterMode>, UnitDropPoint, ExpressionId) {
    let decl = unit.declaration("f", SymbolKind::Function);
    let record = &unit.names().names().index().declarations()[decl.index()];
    let item = record.root();
    let ast = unit.parsed().ast();
    let Item::Function {
        parameters,
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Expression { expression, .. },
                ..
            },
        ..
    } = ast.items().get(item).unwrap().payload()
    else {
        panic!("actual original expression body")
    };
    let signature = unit
        .types()
        .signatures()
        .declaration(decl)
        .unwrap()
        .callable()
        .unwrap();
    assert_eq!(parameters.len(), signature.parameters().len());
    let formals = parameters
        .iter()
        .zip(signature.parameters())
        .map(|(syntax, checked)| {
            let NameMarker::Present(marker) = syntax.name else {
                panic!("actual parameter")
            };
            Formal {
                symbol: checked.symbol().unwrap(),
                ty: checked.ty(),
                marker,
            }
        })
        .collect::<Vec<_>>();
    (
        formals,
        signature.parameters().iter().map(|p| p.mode()).collect(),
        UnitDropPoint::FunctionEntry(UnitItemId::new(record.source_unit(), item)),
        *expression,
    )
}

fn rows(unit: &UnitSource, point: UnitDropPoint) -> Vec<DropView> {
    unit.ownership()
        .drops()
        .iter()
        .filter(|row| row.point() == point)
        .map(DropView::from)
        .collect()
}

fn mode_family(unit: &UnitSource, expected: &[ParameterMode]) -> bool {
    let (formals, checked, _, _) = source_formals(unit);
    formals.len() == expected.len()
        && checked.len() == expected.len()
        && formals
            .iter()
            .zip(checked.iter().zip(expected))
            .all(|(formal, (&actual, &target))| {
                exact_mode(target, actual, unit.ownership().binding_kind(formal.symbol))
            })
}

// Exercise the same point enumerator with a projection of actual Unit rows.
// The wrong-origin projection deliberately escapes the source scope, while
// retaining the actual source-qualified expression emission identity.
#[test]
fn actual_r04_expression_points_reject_extra_and_conditional_rows() {
    let string = format!(
        "{}\nfun unrelated(own other: String): String = other\n",
        Kind::String.original()
    );
    for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
        let unit = analyze("r04-point-neighbor.ko", &string).unwrap();
        unit.assert_frontend_clean();
        let (formals, _, _, body) = source_formals(&unit);
        let source = formals[0].symbol.source_unit();
        let ast = unit.parsed().ast().expressions();
        let Expression::Binary { left, right, .. } = ast.get(body).unwrap().payload() else {
            panic!("actual original binary")
        };
        let unrelated = unit.declaration("unrelated", SymbolKind::Function);
        let foreign_origin =
            unit.names().names().index().declarations()[unrelated.index()].name_span();
        assert_eq!(
            foreign_origin.source_id(),
            ast.get(body).unwrap().span().source_id()
        );
        assert!(foreign_origin.start() > ast.get(body).unwrap().span().end());
        let binary = UnitDropPoint::AfterBinaryOperands(UnitExpressionId::new(source, body));
        let expected = [DropView::exact(
            binary,
            UnitDropTarget::Temporary(UnitExpressionId::new(source, *right)),
            ast.get(*right).unwrap().span(),
        )];
        let actual = unit
            .ownership()
            .drops()
            .iter()
            .map(DropView::from)
            .collect::<Vec<_>>();
        for expr in [body, *left, *right] {
            let id = UnitExpressionId::new(source, expr);
            let expected_binary = if expr == body { &expected[..] } else { &[] };
            let admissible = |projected: &[DropView], conditional: Option<UnitDropPoint>| {
                expression_rows_match(id, expected_binary, |point, expected| {
                    conditional != Some(point)
                        && exact_rows(
                            projected.iter().copied().filter(|row| row.point == point),
                            expected,
                        )
                })
            };
            assert!(admissible(&actual, None));
            let points = [
                UnitDropPoint::AfterExpression(id),
                UnitDropPoint::ControlTransfer(id),
                UnitDropPoint::CallReturn(id),
                UnitDropPoint::LambdaEntry(id),
                UnitDropPoint::BeforeReplacement(id),
                UnitDropPoint::AfterReplacement(id),
                UnitDropPoint::AfterBinaryOperands(id),
            ];
            for point in points {
                let mut wrong = actual.clone();
                wrong.push(DropView::exact(
                    point,
                    UnitDropTarget::Named(formals[0].symbol),
                    foreign_origin,
                ));
                assert!(
                    !admissible(&wrong, None),
                    "extra wrong-origin row at {point:?}"
                );
                assert!(
                    !admissible(&actual, Some(point)),
                    "conditional row at {point:?}"
                );
            }
        }
    }
}

#[test]
fn actual_r04_entry_and_binary_rows_reject_wrong_identity_order_and_modes() {
    let node = Kind::Node.original();
    let string = Kind::String.original();
    for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
        let n = analyze("r04-row-proof.ko", &node).unwrap();
        n.assert_frontend_clean();
        let (formals, _, entry, body) = source_formals(&n);
        let [a, b, value] = formals.as_slice() else {
            panic!("three actual formals")
        };
        assert!(mode_family(&n, &[ParameterMode::Value; 3]));
        let actual = rows(&n, entry);
        let expected = [
            DropView::exact(entry, UnitDropTarget::Named(b.symbol), b.marker),
            DropView::exact(entry, UnitDropTarget::Named(a.symbol), a.marker),
        ];
        assert!(exact_rows(actual.iter().copied(), &expected));
        let rejected = |v: &[DropView]| assert!(!exact_rows(v.iter().copied(), &expected));
        rejected(&actual[..1]);
        rejected(&[actual[0], actual[0]]);
        rejected(&[actual[1], actual[0]]);
        rejected(&[actual[0], actual[1], actual[0]]);
        let mut wrong = actual.clone();
        wrong[0].target = UnitDropTarget::Named(value.symbol);
        rejected(&wrong);
        wrong = actual.clone();
        wrong[0].origin = a.marker;
        rejected(&wrong);
        wrong = actual.clone();
        wrong[0].point =
            UnitDropPoint::ControlTransfer(UnitExpressionId::new(b.symbol.source_unit(), body));
        rejected(&wrong);
        wrong = actual.clone();
        wrong[0].conditional = true;
        rejected(&wrong);
        let mut foreign = SourceMap::new();
        let foreign_id = foreign.add_source("foreign.ko", "b").unwrap();
        wrong = actual.clone();
        wrong[0].origin = foreign.span(foreign_id, 0, 1).unwrap();
        rejected(&wrong);

        let t = analyze("r04-string-row-proof.ko", &string).unwrap();
        t.assert_frontend_clean();
        let (formals, _, entry, body) = source_formals(&t);
        let [unused, text] = formals.as_slice() else {
            panic!("two actual formals")
        };
        assert!(mode_family(
            &t,
            &[ParameterMode::Value, ParameterMode::Borrow]
        ));
        let ast = t.parsed().ast().expressions();
        let Expression::Binary { left, right, .. } = ast.get(body).unwrap().payload() else {
            panic!("actual original binary")
        };
        let source = text.symbol.source_unit();
        let binary = UnitDropPoint::AfterBinaryOperands(UnitExpressionId::new(source, body));
        let entry_expected = [DropView::exact(
            entry,
            UnitDropTarget::Named(unused.symbol),
            unused.marker,
        )];
        let binary_expected = [DropView::exact(
            binary,
            UnitDropTarget::Temporary(UnitExpressionId::new(source, *right)),
            ast.get(*right).unwrap().span(),
        )];
        let entry_actual = rows(&t, entry);
        let binary_actual = rows(&t, binary);
        assert!(exact_rows(entry_actual.iter().copied(), &entry_expected));
        assert!(exact_rows(binary_actual.iter().copied(), &binary_expected));
        let rejected = |v: &[DropView]| assert!(!exact_rows(v.iter().copied(), &binary_expected));
        rejected(&[]);
        rejected(&[binary_actual[0], binary_actual[0]]);
        let mut wrong = binary_actual.clone();
        wrong[0].target = UnitDropTarget::Temporary(UnitExpressionId::new(source, *left));
        rejected(&wrong);
        wrong = binary_actual.clone();
        wrong[0].origin = ast.get(*left).unwrap().span();
        rejected(&wrong);
        wrong = binary_actual.clone();
        wrong[0].point = UnitDropPoint::AfterExpression(UnitExpressionId::new(source, *right));
        rejected(&wrong);
        wrong = binary_actual.clone();
        wrong[0].conditional = true;
        rejected(&wrong);
        assert!(!exact_rows(entry_actual.iter().copied(), &binary_expected));

        // These are distinct legal source contracts, not assertions about the
        // whole default route if some other pre-existing family accepts them.
        for (candidate, expected) in [
            (
                node.replacen("own b: Node", "b: Node", 1),
                &[ParameterMode::Value; 3][..],
            ),
            (
                string.replacen("own unused: String", "unused: String", 1),
                &[ParameterMode::Value, ParameterMode::Borrow][..],
            ),
            (
                string.replacen("text: String", "own text: String", 1),
                &[ParameterMode::Value, ParameterMode::Borrow][..],
            ),
        ] {
            let u = analyze("r04-mode-neighbor.ko", &candidate).unwrap();
            u.assert_frontend_clean();
            assert!(!mode_family(&u, expected));
        }
    }
}
