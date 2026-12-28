use super::*;
use lang_frontend::{
    name_resolution::{SourceUnitInput, index_compilation_unit},
    source::SourceMap,
};

#[test]
fn exact_return_suffix_precedes_both_invariant_owners_and_refuses_wrong_rows() {
    let source = "fun work(): Unit { val older = 1; val younger = 2; while (true) { val item = 3; return } }";
    let mut sources = SourceMap::new();
    let file = sources.add_source("outer-return.ko", source).unwrap();
    let lexed = lang_frontend::lexer::lex(&sources, file).unwrap();
    let parsed = lang_frontend::parser::parse_file(&sources, &lexed).unwrap();
    let inputs = [SourceUnitInput::new(
        "root",
        "outer-return.ko",
        file,
        &parsed,
    )];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let unit = index.source_units()[0].id();
    let jump = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| {
            matches!(
                node.payload(),
                lang_frontend::parser::Expression::Return { .. }
            )
            .then_some(id)
        })
        .unwrap();
    let point = UnitDropPoint::ControlTransfer(UnitExpressionId::new(unit, jump));
    let block = BlockRef(3);
    let markers = ["older", "younger", "item"].map(|name| {
        let start = source.find(name).unwrap();
        sources.span(file, start, start + name.len()).unwrap()
    });
    let [older, younger, carrier] = [Slot(1), Slot(2), Slot(3)];
    let anchor = |owner, origin, start| PeerDrop {
        point,
        block,
        start,
        owner,
        origin,
    };
    let rows = || {
        let drop = |owner, span| RStmt {
            loop_tag: None,
            fresh_loop_tag: None,
            loan_tag: None,
            op: ROp::Drop { owner },
            results: vec![],
            span,
        };
        [
            drop(younger, markers[1]),
            drop(older, markers[0]),
            drop(carrier, markers[2]),
        ]
    };
    let order = |edge, current, rows: &mut [RStmt]| {
        order_carrier_drop(
            RetainedDropSuffix::OuterReturn {
                younger: anchor(younger, markers[1], 0),
                older: anchor(older, markers[0], 1),
            },
            edge,
            current,
            carrier,
            rows,
        )
    };
    let mut real = rows();
    assert!(!order(point, BlockRef(4), &mut real));
    let mut swapped = rows();
    swapped.swap(0, 1);
    assert!(!order(point, block, &mut swapped));
    let mut wrong = rows();
    wrong[1].op = ROp::Drop { owner: younger };
    assert!(!order(point, block, &mut wrong));
    assert!(!order(point, block, &mut rows()[1..]));
    assert!(order(point, block, &mut real));
    assert_eq!(
        real.map(|row| match row.op {
            ROp::Drop { owner } => (owner, row.span),
            _ => panic!("expected bare drops"),
        }),
        [
            (carrier, markers[2]),
            (younger, markers[1]),
            (older, markers[0])
        ]
    );
}
