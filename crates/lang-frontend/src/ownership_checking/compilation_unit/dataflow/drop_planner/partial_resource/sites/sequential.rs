//! Exact sequential Result site recognition.
use super::*;

// Both controls must independently satisfy the same typed companion and
// exact close/return contract. The planner later checks real generation order.
pub(super) fn sequential_result(
    checker: &Checker<'_>,
    item: crate::ast::ItemId,
    parameters: &[ValueParameter],
    elements: &[StatementId],
    requests: &mut BTreeMap<UnitExpressionId, bool>,
) -> Option<(UnitExpressionId, Site)> {
    let [prefix @ .., left, right, exit] = elements else {
        return None;
    };
    if prefix.len() != 4 {
        return None;
    }
    let view = |branch| {
        prefix
            .iter()
            .copied()
            .chain([branch, *exit])
            .collect::<Vec<_>>()
    };
    let (first, mut site) = result_site(
        checker,
        item,
        parameters,
        &view(*left),
        (false, true),
        requests,
    )?;
    let (second, other) = result_site(
        checker,
        item,
        parameters,
        &view(*right),
        (false, true),
        requests,
    )?;
    let row = site.result.as_mut()?;
    let next = other.result?;
    let selector = |id: UnitExpressionId| {
        let Expression::If {
            condition,
            else_branch: None,
            ..
        } = checker
            .parsed
            .ast()
            .expressions()
            .get(id.expression())
            .ok()?
            .payload()
        else {
            return None;
        };
        let (name, negated) = signed_boolean_name(checker, *condition, true)?;
        let place = checker.place(name).ok()??;
        (place.is_root()
            && parameters.iter().any(|p| {
                p.mode_marker.is_none() && checker.marker_symbol(p.name) == Some(&place.root())
            }))
        .then_some((place.root(), negated))
    };
    let first_selector = selector(first)?;
    let second_selector = selector(second)?;
    let (first_root, next_root) = match (row.third, next.third) {
        (Some((root, read)), Some((same_root, same_read)))
            if root == same_root
                && read.call == same_read.call
                && row.output.is_none()
                && next.output.is_none()
                && first_selector == (second_selector.0, false)
                && second_selector.1 =>
        {
            (row.second?.root, root)
        }
        _ => return None,
    };
    // Paired conditional columns share the proven inline carrier layout.
    if checker.typed.symbol_type(first_root)? != checker.typed.symbol_type(next_root)?
        || next.second.is_none()
        || first_selector == second_selector
        || first == second
        || row.call == next.call
        || row.propagation == next.propagation
        || ![row.call, next.call].into_iter().all(|id| {
            checker
                .typed
                .call(id)
                .is_some_and(|call| call.arguments().is_empty())
        })
    {
        return None;
    }
    row.next_close = Some(next.propagation);
    site.sequential = Some([first, second]);
    Some((second, site))
}
