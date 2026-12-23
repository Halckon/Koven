//! Local diagnostic only: observe original admitted facts and the exact Unit rejection.
use super::{SymbolKind, UnitSource};
use lang_frontend::{
    ownership_checking::{
        LoanKind, UnitCallArgumentOwnershipKind, UnitClosureCaptureSource, UnitDropTarget,
        UnitLoanTarget, UnitLoweringFacts,
    },
    type_checking::ParameterMode,
};

const SOURCE: &str = include_str!(
    "../../../../../scripts/loan_kernel/phase2_replay/tests/selected_capture/cb01_selected_capture_repeat.ko"
);
const ESCAPE: &str = include_str!(
    "../../../../../scripts/loan_kernel/phase2_replay/tests/selected_capture/cb01_selected_capture_escape_rejected.ko"
);

#[test]
fn original_cb01_reports_actual_unit_boundary_and_retained_capture_facts() {
    for rooted in [false, true] {
        let analyze = if rooted {
            UnitSource::analyze_rooted
        } else {
            UnitSource::analyze
        };
        let source = analyze("cb01-original.ko", SOURCE).expect("original strict Unit source");
        source.assert_frontend_clean();
        assert_eq!(
            source.sources().source_text(source.parsed().source_id()),
            Ok(SOURCE)
        );
        let owned = source.ownership();
        let [left, right] = owned.captures() else {
            panic!("two actual shared captures: {:?}", owned.captures());
        };
        let roots = [left, right].map(|capture| {
            assert_eq!(capture.borrow_kind(), Some(LoanKind::Shared));
            let UnitClosureCaptureSource::Symbol(root) = capture.source() else {
                panic!("actual captured local owner");
            };
            assert_eq!(root.source_unit(), capture.lambda().source_unit());
            (
                root,
                source.sources().slice(capture.reference_span()).unwrap(),
            )
        });
        assert_ne!(roots[0].0, roots[1].0);
        assert_ne!(left.lambda(), right.lambda());
        let mut names = roots.map(|(_, name)| name);
        names.sort_unstable();
        assert_eq!(names, ["a", "b"]);
        let span_of = |id: lang_frontend::type_checking::UnitExpressionId| {
            source
                .parsed()
                .ast()
                .expressions()
                .get(id.expression())
                .unwrap()
                .span()
        };
        let invoke = source
            .types()
            .calls()
            .iter()
            .find(|call| {
                source.sources().slice(span_of(call.expression())) == Ok("invoke(times, selected)")
            })
            .expect("actual authored invoke call");
        let call = invoke.expression();
        let [times, callback] = invoke.arguments() else {
            panic!("two real argument mappings: {invoke:?}");
        };
        assert_eq!((times.argument_index(), times.parameter_index()), (0, 0));
        assert_eq!(
            (
                callback.argument_index(),
                callback.parameter_index(),
                callback.mode()
            ),
            (1, 1, ParameterMode::Borrow)
        );
        let arguments = owned.call_argument_contracts_for(call).collect::<Vec<_>>();
        let selected = arguments
            .iter()
            .find(|argument| argument.parameter_index() == 1)
            .expect("actual callback argument contract");
        assert_eq!(selected.kind(), UnitCallArgumentOwnershipKind::SharedLoan);
        assert_eq!(
            source.sources().slice(selected.argument_span()),
            Ok("selected")
        );
        eprintln!(
            "rooted={rooted}: captures={:?}; call={invoke:?}; arguments={arguments:?}",
            owned.captures()
        );
        eprintln!(
            "selected-origin={:?}; existing terminal alias receipt={:?}",
            owned.callable_origin(selected.argument()),
            owned.conditional_alias_view(call)
        );
        for (root, name) in roots {
            let related_loans = owned
                .loans()
                .iter()
                .filter(|fact| match fact.target() {
                    UnitLoanTarget::Place(place) => place.root() == root,
                    _ => false,
                })
                .collect::<Vec<_>>();
            let drops = owned
                .drops()
                .iter()
                .filter(|fact| fact.target() == UnitDropTarget::Named(root))
                .collect::<Vec<_>>();
            eprintln!("root {name} {root:?}: loans={related_loans:?}; actual drops={drops:?}");
        }
        eprintln!(
            "call loans={:?}",
            owned
                .loans()
                .iter()
                .filter(|fact| fact.call() == call)
                .collect::<Vec<_>>()
        );
        // The actual original entry; never replace the source or construct synthetic facts.
        match source.lower_entry(source.declaration("main", SymbolKind::Function)) {
            Ok((program, _)) => {
                crate::ssa::verify::verify_program(&program).unwrap();
                eprintln!("original Unit now lowers; no native/Project execution measured");
            }
            Err(error) => {
                eprintln!(
                    "actual Unit rejection: {error:?}; source slice={:?}",
                    error.span.map(|span| source.sources().slice(span))
                );
            }
        }
        let Err(escape) = analyze("cb01-original-escape.ko", ESCAPE) else {
            panic!("the original escape must remain rejected");
        };
        assert!(
            escape
                .report
                .diagnostics
                .iter()
                .any(|(stage, diagnostic)| *stage == "ownership"
                    && diagnostic.code().to_string() == "L0137")
        );
    }
}
