//! Admit the local Range descriptor and its direct metadata child.
use super::*;

// The lexical exception applies only to descriptor owners and direct metadata
// children that the refine range builder can recognize.
pub(super) fn is_local_range_binding(
    file: &lang_frontend::parser::ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
) -> bool {
    let source_unit = fact.binding().source_unit();
    if fact.initializer().source_unit() != source_unit
        || !matches!(fact.origin(), UnitLoanTarget::Place(place) if place.is_root())
    {
        return false;
    }
    let Ok(expression) = crate::ssa::borrow_result_support::ungroup(
        file,
        fact.initializer().expression(),
        fact.marker_span(),
    ) else {
        return false;
    };
    let id = UnitExpressionId::new(source_unit, expression);
    let ty = typed.expression_type(id);
    if ty != typed.symbol_type(fact.binding())
        || !matches!(
            ty.and_then(|ty| typed.types().get(ty)),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::View,
                ..
            })
        )
    {
        return false;
    }
    match fact.storage() {
        BorrowBindingStorage::NewRangeDescriptor => {
            fact.source_loan().is_some_and(|loan| loan.call() == id)
                && typed.call(id).is_some_and(|call| {
                    matches!(call.result_source(), CallableResultSource::Carrier(_))
                })
        }
        BorrowBindingStorage::BorrowedCarrierMetadata if fact.source_loan().is_none() => {
            let Some(parent) = fact
                .parent()
                .filter(|parent| parent.source_unit() == source_unit)
            else {
                return false;
            };
            let bindings = owned.borrow_results().bindings();
            let Ok(index) = bindings.binary_search_by_key(&parent, |binding| binding.binding())
            else {
                return false;
            };
            let parent_fact = &bindings[index];
            parent_fact.storage() == BorrowBindingStorage::NewRangeDescriptor
                && parent_fact.origin() == fact.origin()
                && typed.symbol_type(parent) == ty
                && file.ast().expressions().get(expression).is_ok_and(|node| {
                    matches!(node.payload(), Expression::Name)
                        && names.names().references().iter().any(|reference| {
                            reference.source_unit() == source_unit
                                && reference.span() == node.span()
                                && reference.target() == &UnitReferenceTarget::Symbol(parent)
                        })
                })
        }
        _ => false,
    }
}

// The qualified authority is for this if's exact single transfer, not merely
// any independently valid jump that happens to occur in the same source.
pub(super) fn exact_range_loop_transfer_arm(
    file: &lang_frontend::parser::ParsedFile,
    typed: &CompilationUnitTypes,
    control: UnitExpressionId,
    transfer: NamedRangeLoopTransfer<UnitExpressionId>,
) -> bool {
    let (NamedRangeLoopTransfer::Break(jump)
    | NamedRangeLoopTransfer::Continue(jump)
    | NamedRangeLoopTransfer::Return(jump)) = transfer;
    if jump.source_unit() != control.source_unit() {
        return false;
    }
    let ast = file.ast();
    let Ok(control) = ast.expressions().get(control.expression()) else {
        return false;
    };
    let Expression::If {
        then_branch,
        else_branch: None,
        ..
    } = control.payload()
    else {
        return false;
    };
    let Ok(arm) = ast.statements().get(*then_branch) else {
        return false;
    };
    let Statement::ControlBody { elements } = arm.payload() else {
        return false;
    };
    if let [prefix, terminal] = elements.as_slice()
        && matches!(transfer, NamedRangeLoopTransfer::Return(_))
    {
        let Ok(prefix) = ast.statements().get(*prefix) else {
            return false;
        };
        let Statement::Expression { expression: print } = prefix.payload() else {
            return false;
        };
        let Ok(call) = ast.expressions().get(*print) else {
            return false;
        };
        let Expression::Call { arguments, .. } = call.payload() else {
            return false;
        };
        let [literal] = arguments.as_slice() else {
            return false;
        };
        let Ok(argument) = ast.expressions().get(literal.value) else {
            return false;
        };
        let Expression::String { parts } = argument.payload() else {
            return false;
        };
        return typed.call(UnitExpressionId::new(jump.source_unit(), *print)).is_some_and(|call| call.prints_line())
            && parts.iter().all(|part| matches!(part, lang_frontend::parser::StringPart::Text(_)))
            && ast.statements().get(*terminal).is_ok_and(|node|
                matches!(node.payload(), Statement::Expression { expression } if *expression == jump.expression()))
            && ast.expressions().get(jump.expression()).is_ok_and(|node|
                matches!(node.payload(), Expression::Return { value: None, .. }));
    }
    let [only] = elements.as_slice() else {
        return false;
    };
    let Ok(node) = ast.statements().get(*only) else {
        return false;
    };
    let node = match (transfer, node.payload()) {
        (NamedRangeLoopTransfer::Return(_), Statement::Block { elements }) => {
            let [only] = elements.as_slice() else {
                return false;
            };
            let Ok(node) = ast.statements().get(*only) else {
                return false;
            };
            node
        }
        _ => node,
    };
    matches!(node.payload(), Statement::Expression { expression } if *expression == jump.expression())
        && ast.expressions().get(jump.expression()).is_ok_and(|node| {
            matches!(
                (transfer, node.payload()),
                (NamedRangeLoopTransfer::Break(_), Expression::Break { .. })
                    | (
                        NamedRangeLoopTransfer::Continue(_),
                        Expression::Continue { .. }
                    )
                    | (
                        NamedRangeLoopTransfer::Return(_),
                        Expression::Return { value: None, .. }
                    )
            )
        })
}
