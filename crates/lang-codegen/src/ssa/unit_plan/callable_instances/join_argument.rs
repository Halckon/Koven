//! Borrow arguments whose concrete callable is selected at run time (ADR-0034 §4).
//!
//! No single origin exists for the selected value, so no token is frozen for the argument.
//! Refine requires one concrete layout across the arms before it lends the result.
use super::*;
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    parser::{Item, NameMarker, VariableKind},
};

impl CallablePlanner<'_> {
    /// Every continuing arm must be planned by another worklist already: a direct factory call,
    /// a known function (planned from its address), or a nested join of those. A local `val`
    /// stands for its initializer; any other name without an origin stays unknown.
    pub(super) fn is_planned_callable_join(
        &mut self,
        parsed: &ParsedFile,
        argument: UnitExpressionId,
        span: Span,
    ) -> Result<bool, LoweringError> {
        if let Some(&planned) = self.callable_joins.get(&argument) {
            return Ok(planned);
        }
        let planned = self.check_callable_join(parsed, argument, span)?;
        self.callable_joins.insert(argument, planned);
        Ok(planned)
    }

    fn check_callable_join(
        &mut self,
        parsed: &ParsedFile,
        argument: UnitExpressionId,
        span: Span,
    ) -> Result<bool, LoweringError> {
        #[cfg(test)]
        {
            self.plan.callable_join_visits += 1;
        }
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        let root = crate::ssa::borrow_result_support::ungroup(parsed, argument.expression(), span)?;
        let node = parsed
            .ast()
            .expressions()
            .get(root)
            .map_err(|_| missing())?;
        let branches: Vec<_> = match node.payload() {
            Expression::Name => {
                return match self.local_initializer(parsed, argument, node.span()) {
                    Some(initializer) => self.is_planned_callable_join(parsed, initializer, span),
                    None => Ok(false),
                };
            }
            Expression::If {
                then_branch,
                else_branch: Some(else_branch),
                ..
            } => {
                vec![*then_branch, *else_branch]
            }
            Expression::When { entries, .. } => {
                let reachable = self
                    .typed
                    .when_closed_after(UnitExpressionId::new(argument.source_unit(), root))
                    .unwrap_or(entries.len());
                entries.iter().take(reachable).map(|e| e.body).collect()
            }
            _ => return Ok(false),
        };
        if branches.is_empty() {
            return Ok(false);
        }
        for branch in branches {
            let mut stmt = parsed
                .ast()
                .statements()
                .get(branch)
                .map_err(|_| missing())?;
            if let Statement::Block { elements } | Statement::ControlBody { elements } =
                stmt.payload()
            {
                let Some(&last) = elements.last() else {
                    return Ok(false);
                };
                stmt = parsed.ast().statements().get(last).map_err(|_| missing())?;
            }
            let Statement::Expression { expression } = stmt.payload() else {
                return Ok(false);
            };
            let tail = crate::ssa::borrow_result_support::ungroup(parsed, *expression, span)?;
            let tail_id = UnitExpressionId::new(argument.source_unit(), tail);
            let is_factory = self.typed.call(tail_id).is_some_and(|call| {
                matches!(call.target(), UnitCallTarget::Declaration(_))
                    && call.receiver().is_none()
                    && matches!(
                        self.typed.types().get(call.return_type()),
                        Some(UnitTypeKind::Function { .. })
                    )
            });
            let is_known_function = self
                .owned
                .callable_origin(tail_id)
                .is_some_and(|fact| matches!(fact.origin(), UnitCallableOrigin::KnownFunction(_)));
            if !is_factory
                && !is_known_function
                && !self.is_planned_callable_join(parsed, tail_id, span)?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The initializer of the immutable local this name refers to.
    fn local_initializer(
        &self,
        parsed: &ParsedFile,
        name: UnitExpressionId,
        reference: Span,
    ) -> Option<UnitExpressionId> {
        let names = self.names.names();
        let [reference] = names.references_at(name.source_unit(), reference) else {
            return None;
        };
        let UnitReferenceTarget::Symbol(symbol) = *reference.target() else {
            return None;
        };
        if symbol.source_unit() != name.source_unit() {
            return None;
        }
        let declared = names
            .source_units()
            .get(symbol.source_unit().index())?
            .resolution()
            .symbols()
            .get(symbol.symbol().index())?
            .span();
        parsed
            .ast()
            .items()
            .iter()
            .find_map(|(_, item)| match item.payload() {
                Item::Variable {
                    kind: VariableKind::Val,
                    name: NameMarker::Present(present),
                    initializer,
                    ..
                } if *present == declared => {
                    Some(UnitExpressionId::new(name.source_unit(), *initializer))
                }
                _ => None,
            })
    }
}
