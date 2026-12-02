//! Candidate control-shape index for conditional resource cleanup.
use super::*;

// Recognize once, lazily after the first potentially partial resource split.
// Dynamic checks, not this index, authenticate roots, effects and completion.
pub(super) fn sites(checker: &Checker<'_>) -> BTreeMap<UnitExpressionId, Site> {
    let ast = checker.parsed.ast();
    let expression = |id| {
        let Statement::Expression { expression } = ast.statements().get(id).ok()?.payload() else {
            return None;
        };
        Some(*expression)
    };
    checker
        .parsed
        .roots()
        .iter()
        .filter_map(|&item| {
            let Item::Function {
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Block(body),
                        ..
                    },
                type_parameters,
                extension_receiver: None,
                parameters,
                ..
            } = ast.items().get(item).ok()?.payload()
            else {
                return None;
            };
            if !type_parameters.is_empty() || !matches!(parameters.len(), 1..=3) {
                return None;
            }
            let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
                return None;
            };
            let sequence = match elements.as_slice() {
                [_, _, _, first, second, _, _] if parameters.len() == 2 => Some([
                    checker.unit_expression(expression(*first)?),
                    checker.unit_expression(expression(*second)?),
                ]),
                _ => None,
            };
            let (first, second, split, returned, early) = match elements.as_slice() {
                [first, _, last, _, split, _, returned] if sequence.is_some() => {
                    (*first, *last, *split, *returned, None)
                }
                [first, second, split, _, returned] if parameters.len() <= 2 => {
                    (*first, *second, *split, *returned, None)
                }
                [first, _, last, split, _, returned] if parameters.len() == 1 => {
                    (*first, *last, *split, *returned, None)
                }
                [first, second, split, dispatch, output, returned] if parameters.len() >= 2 => (
                    *first,
                    *second,
                    *split,
                    *returned,
                    Some((*dispatch, *output)),
                ),
                _ => return None,
            };
            // A one-formal six-statement body is the separate two-column
            // slice: three lexical owners, two Own calls, one common exit.
            let (first, second, split, returned, early, middle) = match elements.as_slice() {
                [first, middle, last, _, split, _, returned] if sequence.is_some() => {
                    (*first, *last, *split, *returned, None, Some(*middle))
                }
                [first, middle, last, split, _, returned] if parameters.len() == 1 => {
                    (*first, *last, *split, *returned, None, Some(*middle))
                }
                _ => (first, second, split, returned, early, None),
            };
            for statement in [Some(first), middle, Some(second)].into_iter().flatten() {
                let Statement::LocalVariable { declaration } =
                    ast.statements().get(statement).ok()?.payload()
                else {
                    return None;
                };
                let Item::Variable { initializer, .. } =
                    ast.items().get(*declaration).ok()?.payload()
                else {
                    return None;
                };
                let descriptor = checker
                    .typed
                    .construction(checker.unit_expression(*initializer))?;
                if checker.typed.is_resource_type(descriptor.result_type()) != Some(true) {
                    return None;
                }
            }
            let control = expression(split)?;
            let returned = checker.unit_expression(expression(returned)?);
            let Expression::If { condition, .. } = ast.expressions().get(control).ok()?.payload()
            else {
                return None;
            };
            if checker
                .typed
                .expression_type(checker.unit_expression(*condition))
                != checker.typed.types().builtin(BuiltinType::Boolean)
                || !matches!(
                    ast.expressions().get(*condition).ok()?.payload(),
                    Expression::Name
                )
            {
                return None;
            }
            let control = checker.unit_expression(control);
            let early = if let Some((dispatch, output)) = early {
                Some(early_exit(checker, control, dispatch, output, returned)?)
            } else {
                sole_common_exit(checker, control, returned)?;
                None
            };
            if let Some([first, second]) = sequence {
                let selector = |control: UnitExpressionId| {
                    let Expression::If {
                        condition,
                        else_branch: Some(_),
                        ..
                    } = ast.expressions().get(control.expression()).ok()?.payload()
                    else {
                        return None;
                    };
                    let expression = checker.unit_expression(*condition);
                    let place = checker.place(*condition).ok()??;
                    (place.is_root()
                        && checker.symbol_kind(place.root())
                            == Some(crate::name_resolution::SymbolKind::ValueParameter)
                        && checker.typed.expression_type(expression)
                            == checker.typed.types().builtin(BuiltinType::Boolean)
                        && matches!(
                            ast.expressions().get(*condition).ok()?.payload(),
                            Expression::Name
                        ))
                    .then_some(place.root())
                };
                if selector(first)? == selector(second)? {
                    return None;
                }
            }
            Some((
                control,
                Site {
                    callable: UnitItemId::new(checker.source_unit, item),
                    returned,
                    parameter_count: parameters.len(),
                    early,
                    multiple: middle.is_some(),
                    sequential: sequence,
                },
            ))
        })
        .flat_map(|(control, site)| {
            std::iter::once((control, site)).chain(site.sequential.map(|[first, _]| (first, site)))
        })
        .collect()
}
