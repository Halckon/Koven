//! Source-qualified frontend ownership facts for the nullable branch fixtures.
use super::*;
use lang_frontend::{
    ownership_checking::{
        LoanKind as FrontendLoanKind, UnitCallArgumentOwnershipKind, UnitLoanTarget,
    },
    type_checking::ParameterMode,
};

pub(super) fn assert_products(
    source: &UnitSource,
    outer: &Control,
    inner: &IfSource,
    shape: Shape,
) {
    let OwnedProducts::Basic(typed, owned) = &source.products else {
        panic!("real Basic Unit")
    };
    let typed = typed.types();
    let owned = owned.ownership();
    let symbol = root(source, outer.subject);
    let descriptor = typed
        .nullable_when(outer.id)
        .expect("original real When descriptor");
    assert_eq!(descriptor.expression(), outer.id);
    assert_eq!(descriptor.subject(), outer.subject);
    assert_eq!(descriptor.subject_reference(), Some(outer.subject));
    assert_eq!(descriptor.stable_symbol(), Some(symbol));
    assert!(descriptor.source_generation().is_some());
    let plan = owned
        .nullable_when(outer.id)
        .expect("same-analysis When plan");
    assert_eq!(plan.descriptor(), descriptor);
    assert!(
        plan.uses().is_empty(),
        "replacement invalidates every old use witness"
    );
    let place = plan.source_place().unwrap();
    assert!(place.is_root());
    assert_eq!(place.root(), symbol);
    let comparison = typed
        .null_comparison(inner.comparison)
        .expect("fresh actual If comparison");
    assert_eq!(comparison.expression(), inner.comparison);
    assert_eq!(comparison.symbol(), symbol);
    assert_eq!(comparison.nullable_type(), descriptor.nullable_type());
    assert_eq!(comparison.non_null_when_true(), shape.non_null_when_true);
    assert_eq!(Some(comparison.nullable_type()), typed.symbol_type(symbol));
    assert_eq!(
        typed.expression_type(inner.subject),
        Some(comparison.nullable_type())
    );
    assert!(typed.non_null_use(inner.subject).is_none());
    assert!(contains(outer.entries[1].1, inner.span));
    assert!(contains(inner.present, span(source, inner.call)));
    assert!(contains(inner.span, span(source, inner.condition)));
    let actual = typed.call(inner.call).expect("actual source call contract");
    let observe = source.declaration("observe", SymbolKind::Function);
    assert_eq!(actual.target(), UnitCallTarget::Declaration(observe));
    assert!(actual.receiver().is_none());
    let [mapping] = actual.arguments() else {
        panic!("one source argument")
    };
    assert_eq!(mapping.mode(), ParameterMode::Borrow);
    assert_eq!(mapping.argument_index(), 0);
    let mut current = inner.argument;
    loop {
        let proof = typed
            .non_null_use(current)
            .expect("fresh real If non-null use");
        assert_eq!(proof.expression(), current);
        assert_eq!(proof.symbol(), symbol);
        assert_eq!(proof.declared_type(), comparison.nullable_type());
        assert_eq!(proof.narrowed_type(), descriptor.inner_type());
        assert_eq!(
            typed.types().get(proof.declared_type()),
            Some(&UnitTypeKind::Nullable(proof.narrowed_type()))
        );
        assert!(
            typed.nullable_when_use(current).is_none(),
            "never revive the old generation"
        );
        assert!(owned.nullable_when_use(current).is_none());
        let node = source
            .parsed
            .ast()
            .expressions()
            .get(current.expression())
            .unwrap();
        match node.payload() {
            Expression::Group { expression } => {
                current = UnitExpressionId::new(current.source_unit(), *expression);
            }
            Expression::Name => break,
            _ => panic!("only real Name/Group roots"),
        }
    }
    let contracts = owned
        .call_argument_contracts_for(inner.call)
        .collect::<Vec<_>>();
    let [contract] = contracts.as_slice() else {
        panic!("one exact original ownership contract")
    };
    assert_eq!(contract.argument(), inner.argument);
    assert_eq!(contract.kind(), UnitCallArgumentOwnershipKind::SharedLoan);
    assert_eq!(contract.parameter_type(), mapping.parameter_type());
    assert_eq!(contract.parameter_index(), mapping.parameter_index());
    assert_eq!(contract.argument_span(), span(source, inner.argument));
    assert_eq!(contract.call_span(), span(source, inner.call));
    assert!(!contract.crosses_thread());
    let loans = owned
        .loans()
        .iter()
        .filter(|fact| fact.call() == inner.call)
        .collect::<Vec<_>>();
    let [loan] = loans.as_slice() else {
        panic!("one real owned Shared loan")
    };
    assert_eq!(loan.argument(), inner.argument);
    assert_eq!(loan.kind(), FrontendLoanKind::Shared);
    assert_eq!(loan.begin_span(), span(source, inner.argument));
    assert_eq!(loan.end_span(), span(source, inner.call));
    let UnitLoanTarget::Place(place) = loan.target() else {
        panic!("whole current root")
    };
    assert!(place.is_root());
    assert_eq!(place.root(), symbol);
    assert!(
        !owned
            .value_deliveries()
            .iter()
            .any(|fact| fact.call() == inner.call)
    );
    let (assignment, assignment_span) = expression(source, outer.span, "x = replacement");
    let assignment = typed
        .assignment(assignment)
        .expect("actual replacement storage fact");
    assert_eq!(root(source, assignment.target()), symbol);
    assert_eq!(Some(assignment.target_type()), typed.symbol_type(symbol));
    assert!(assignment.falls_through());
    let replacement = root(source, assignment.value());
    assert_ne!(replacement, symbol);
    let old_origin = symbol_span(source, symbol);
    let unused_origin = symbol_span(source, replacement);
    assert_eq!(source.sources.slice(old_origin), Ok("x"));
    assert_eq!(source.sources.slice(unused_origin), Ok("replacement"));
    let targets = [
        UnitDropTarget::Named(symbol),
        UnitDropTarget::Named(replacement),
    ];
    let actual = owned
        .drops()
        .iter()
        .filter(|fact| targets.contains(&fact.target()))
        .map(|fact| (fact.target(), fact.point(), fact.value_origin()))
        .collect::<Vec<_>>();
    let expected = [
        (
            targets[0],
            UnitDropPoint::AfterExpression(outer.subject),
            old_origin,
        ),
        (
            targets[1],
            UnitDropPoint::BranchExit {
                control: outer.id,
                branch: 0,
            },
            unused_origin,
        ),
        (
            targets[0],
            UnitDropPoint::BranchExit {
                control: inner.id,
                branch: inner.null_index,
            },
            assignment_span,
        ),
        (
            targets[0],
            UnitDropPoint::CallReturn(inner.call),
            assignment_span,
        ),
    ];
    assert_eq!(
        actual.len(),
        expected.len(),
        "no extra generation cleanup obligations"
    );
    for expected in expected {
        assert_eq!(
            actual.iter().filter(|fact| **fact == expected).count(),
            1,
            "one exact source-qualified drop fact: {expected:?}"
        );
    }
}
