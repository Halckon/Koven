//! Keep the verified view's parent loan through the one lexical wrapper drop.
use super::*;
use lang_frontend::parser::{Item, NameMarker, Statement, VariableKind};
use lang_frontend::type_checking::UnitCallTarget;

impl Builder<'_, '_> {
    pub(super) fn shared_wrapper_binding(
        &self,
        lambda: ExpressionId,
        symbol: UnitSymbolId,
        span: Span,
    ) -> Result<(Slot, usize), LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let plan = (|| {
            let RefineBody::Block(scope) = self.inputs.body else {
                return None;
            };
            let ast = self.inputs.parsed.ast();
            let lexical = ast.statements().get(scope).ok()?;
            let Statement::Block { elements } = lexical.payload() else {
                return None;
            };
            let [previous, wrapper, terminal] = elements.as_slice() else {
                return None;
            };
            let decl = |statement| {
                let Statement::LocalVariable { declaration } =
                    ast.statements().get(statement).ok()?.payload()
                else {
                    return None;
                };
                let Item::Variable {
                    kind: VariableKind::Val,
                    name: NameMarker::Present(name),
                    initializer,
                    ..
                } = ast.items().get(*declaration).ok()?.payload()
                else {
                    return None;
                };
                Some((
                    self.declared_symbol(*name).ok()?,
                    self.ungrouped_expr(*initializer).ok()?,
                ))
            };
            let (previous, previous_literal) = decl(*previous)?;
            let (wrapper, wrapper_literal) = decl(*wrapper)?;
            let (_, terminal) = decl(*terminal)?;
            if previous != symbol || wrapper_literal != lambda || previous == wrapper {
                return None;
            }
            let Expression::Lambda { body, .. } = self.node(lambda).ok()?.0 else {
                return None;
            };
            let Statement::LambdaBody { elements } = ast.statements().get(body).ok()?.payload()
            else {
                return None;
            };
            let [call_statement] = elements.as_slice() else {
                return None;
            };
            let (_, nested) = decl(*call_statement)?;
            let unique_call = |expression, expected| {
                let (
                    Expression::Call {
                        callee, arguments, ..
                    },
                    _,
                ) = self.node(expression).ok()?
                else {
                    return None;
                };
                let (Expression::Name, at) = self.node(self.ungrouped_expr(callee).ok()?).ok()?
                else {
                    return None;
                };
                let d = self.inputs.typed.call(self.unit(expression))?;
                if self.reference(at).ok()? != expected
                    || !arguments.is_empty()
                    || d.target() != UnitCallTarget::FunctionValue
                    || d.receiver().is_some()
                    || d.aborts()
                    || d.borrow_return().is_some()
                    || !d.arguments().is_empty()
                    || !self.is_unit(self.expression_type(expression).ok()?)
                {
                    return None;
                }
                let k = (at.start(), at.end());
                let scope = lexical.span();
                self.inputs
                    .references
                    .range((scope.start(), 0)..(scope.end(), 0))
                    .filter_map(|(key, symbol)| (*symbol == expected).then_some(*key))
                    .eq([k])
                    .then_some(())
            };
            unique_call(nested, previous)?;
            unique_call(terminal, wrapper)?;
            let prior = self.inputs.callables.get(&self.unit(previous_literal))?;
            let [capture] = prior.captures.as_slice() else {
                return None;
            };
            if capture.mode != lang_frontend::ownership_checking::ClosureCaptureMode::Shared {
                return None;
            }
            let rows = self.collect_drops(UnitDropPoint::CallReturn(self.unit(terminal)));
            let [
                (ordinal, UnitDropTarget::Named(g), _),
                (_, UnitDropTarget::Named(p), _),
                (_, UnitDropTarget::Named(backing), _),
            ] = rows.as_slice()
            else {
                return None;
            };
            if (*g, *p, *backing) != (wrapper, previous, capture.symbol) {
                return None;
            }
            let &source = self.bindings.get(&previous)?;
            (self.body.slots[source.0] == EntityType::Value(prior.callable))
                .then_some((source, *ordinal))
        })();
        plan.ok_or_else(missing)
    }
}
