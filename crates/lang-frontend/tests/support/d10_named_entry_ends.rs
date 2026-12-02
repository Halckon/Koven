//! Check the complete published sequence separately from the sealed wrapper slice.
use lang_frontend::{
    name_resolution::ValidatedCompilationUnitNames,
    ownership_checking::{
        CompilationUnitOwnership, LoanKind, UnitDirectCallLoanEndFact, UnitDropPoint,
        UnitLoanTarget,
    },
    parser::{Expression, ParsedFile},
    source::SourceMap,
};

pub(super) fn assert_ends(
    sources: &SourceMap,
    names: &ValidatedCompilationUnitNames,
    parsed: &[ParsedFile],
    owned: &CompilationUnitOwnership,
    wrapper: &[UnitDirectCallLoanEndFact; 2],
    wrapper_first: bool,
) {
    const PRINT: [(&str, &str, usize); 2] = [("println(a)", "a", 0), ("println(b)", "b", 0)];
    const WRAP: [(&str, &str, usize); 2] = [("run(p, c)", "c", 0), ("run(p, c)", "p", 1)];
    let ends = owned.direct_call_loan_ends();
    assert_eq!(
        ends.len(),
        4,
        "two print ends and two sealed wrapper ends: {ends:?}"
    );
    let (expected, wrapper_range) = if wrapper_first {
        ([WRAP, PRINT], 0..2)
    } else {
        ([PRINT, WRAP], 2..4)
    };
    assert_eq!(&ends[wrapper_range], wrapper);
    for (end, (call_text, arg_text, order)) in ends.iter().zip(expected.into_iter().flatten()) {
        let loan = end.loan();
        assert!(owned.loans().contains(loan));
        assert_eq!(loan.kind(), LoanKind::Shared);
        let call = loan.call();
        let arg = loan.argument();
        assert_eq!(arg.source_unit(), call.source_unit());
        assert_eq!(end.point(), UnitDropPoint::CallReturn(call));
        assert_eq!(
            (end.preceding_call_loan_ends(), end.preceding_drops()),
            (order, 0)
        );
        let source = names.names().index().source_units()[call.source_unit().index()].source_id();
        let ast = parsed
            .iter()
            .find(|p| p.source_id() == source)
            .unwrap()
            .ast();
        let call_node = ast.expressions().get(call.expression()).unwrap();
        let arg_node = ast.expressions().get(arg.expression()).unwrap();
        assert_eq!(sources.slice(call_node.span()).unwrap(), call_text);
        assert_eq!(sources.slice(arg_node.span()).unwrap(), arg_text);
        let Expression::Call { arguments, .. } = call_node.payload() else {
            panic!("actual call node at {call_text}");
        };
        let index = usize::from(arg_text == "c");
        assert_eq!(arguments[index].value, arg.expression());
        assert!(matches!(arg_node.payload(), Expression::Name));
        assert!(matches!(loan.target(), UnitLoanTarget::Place(place)
            if place.is_root() && place.root().source_unit() == call.source_unit()));
    }
}
