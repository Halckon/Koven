//! A resource created and retired entirely on the normal while body edge.
use super::{
    CompilationUnitTypes, DeclarationId, Span, UnitDropPoint, UnitExpressionId, UnitItemId,
    UnitOwnershipDeferredFact, UnitSymbolId, UnitTypeId,
};
use crate::{
    ast::ExpressionId,
    ownership_checking::OwnershipDeferredReason,
    parser::{Expression, FunctionBody, FunctionForm, Item, LiteralKind, ParsedFile, Statement},
    type_checking::{
        BuiltinType, CallableResultSource, NominalKind, ParameterMode, UnitCallTarget,
        UnitStatementId, UnitTypeKind,
    },
};

// Ordinary path analysis intentionally does not fold literal loop guards.
// This receipt authenticates only the narrower runtime-conditional case.
pub(super) fn is_runtime_guard_shape(parsed: &ParsedFile, mut id: ExpressionId) -> bool {
    loop {
        let Ok(row) = parsed.ast().expressions().get(id) else {
            return false;
        };
        match row.payload() {
            Expression::Group { expression } => id = *expression,
            Expression::Literal(LiteralKind::Boolean(_)) => return false,
            _ => return true,
        }
    }
}

/// Receipt for one fresh resource closed on a normal loop body edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedLoopResource {
    pub(super) callable: UnitItemId,
    pub(super) marker: UnitOwnershipDeferredFact,
    pub(super) loop_statement: UnitStatementId,
    pub(super) body: UnitStatementId,
    pub(super) cleanup: UnitDropPoint,
    pub(super) condition: UnitExpressionId,
    pub(super) control: UnitExpressionId,
    pub(super) formed: UnitExpressionId,
    pub(super) original: Span,
    pub(super) resource: UnitTypeId,
    pub(super) root: UnitSymbolId,
    pub(super) call: UnitExpressionId,
    pub(super) argument: UnitExpressionId,
    pub(super) callee: DeclarationId,
    pub(super) absent_arm: usize,
}

impl PreparedLoopResource {
    /// Containing callable of the checked loop.
    pub fn callable(&self) -> UnitItemId {
        self.callable
    }
    /// Source-qualified while statement.
    pub fn loop_statement(&self) -> UnitStatementId {
        self.loop_statement
    }
    /// Loop body owning the fresh resource.
    pub fn body(&self) -> UnitStatementId {
        self.body
    }
    /// Exact normal body completion point, before the backedge.
    pub fn cleanup(&self) -> UnitDropPoint {
        self.cleanup
    }
    /// Source-qualified runtime while guard.
    pub fn condition(&self) -> UnitExpressionId {
        self.condition
    }
    /// Inner conditional that can transfer the resource.
    pub fn control(&self) -> UnitExpressionId {
        self.control
    }
    /// Actual expression that constructs the iteration-local resource.
    pub fn formed(&self) -> UnitExpressionId {
        self.formed
    }
    /// Source span of the original local resource definition.
    pub fn original(&self) -> Span {
        self.original
    }
    /// Type of the iteration-local resource.
    pub fn resource(&self) -> UnitTypeId {
        self.resource
    }
    /// Binding of the iteration-local resource.
    pub fn root(&self) -> UnitSymbolId {
        self.root
    }
    /// Actual call that takes ownership on one arm.
    pub fn call(&self) -> UnitExpressionId {
        self.call
    }
    /// Actual argument transferred to the consuming call.
    pub fn argument(&self) -> UnitExpressionId {
        self.argument
    }
    /// Resolved consuming declaration.
    pub fn callee(&self) -> DeclarationId {
        self.callee
    }
    /// Index of the arm where ownership was transferred, not retained.
    pub fn absent_arm(&self) -> usize {
        self.absent_arm
    }

    pub(super) fn validates(
        &self,
        key: UnitExpressionId,
        typed: &CompilationUnitTypes,
        parsed: &ParsedFile,
    ) -> bool {
        let source = key.source_unit();
        if self.control != key
            || self.marker.expression() != key
            || self.marker.reason() != OwnershipDeferredReason::ResourceLifetime
            || self.absent_arm > 1
            || self.cleanup != UnitDropPoint::AfterStatement(self.body)
            || self.callable.source_unit() != source
            || self.root.source_unit() != source
            || self.loop_statement.source_unit() != source
            || self.body.source_unit() != source
            || self.loop_statement == self.body
            || self.original.source_id() != parsed.source_id()
            || ![self.condition, self.formed, self.call, self.argument]
                .into_iter()
                .all(|id| id.source_unit() == source && id != key)
            || typed.symbol_type(self.root) != Some(self.resource)
            || typed.expression_type(self.argument) != Some(self.resource)
            || typed.is_resource_type(self.resource) != Some(true)
            || typed.ordinary_boolean_outcomes(self.condition) != (true, true)
            || !is_runtime_guard_shape(parsed, self.condition.expression())
            || !typed
                .construction(self.formed)
                .is_some_and(|desc| desc.result_type() == self.resource)
        {
            return false;
        }
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = typed.types().get(self.resource)
        else {
            return false;
        };
        if !arguments.is_empty()
            || !typed
                .signatures()
                .declaration(*declaration)
                .and_then(|row| row.nominal())
                .is_some_and(|row| row.kind() == NominalKind::Class)
        {
            return false;
        }
        let ast = parsed.ast();
        let Ok(callable) = ast.items().get(self.callable.item()) else {
            return false;
        };
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(block),
                    ..
                },
            type_parameters,
            extension_receiver: None,
            ..
        } = callable.payload()
        else {
            return false;
        };
        if !type_parameters.is_empty() || !parsed.roots().contains(&self.callable.item())
            || !ast.statements().get(*block).is_ok_and(|row| {
                matches!(row.payload(), Statement::Block { elements } if elements.contains(&self.loop_statement.statement()))
            }) || !ast.statements().get(self.loop_statement.statement()).is_ok_and(|row| {
                matches!(row.payload(), Statement::While { condition, body, .. }
                    if *condition == self.condition.expression() && *body == self.body.statement())
            })
        { return false; }
        let expr = |id| ast.expressions().get(id).ok();
        let expr_stmt = |id| {
            ast.statements()
                .get(id)
                .ok()
                .and_then(|row| match row.payload() {
                    Statement::Expression { expression } => Some(*expression),
                    _ => None,
                })
        };
        let Ok(body) = ast.statements().get(self.body.statement()) else {
            return false;
        };
        let Statement::Block { elements } = body.payload() else {
            return false;
        };
        let [formation, split, ..] = elements.as_slice() else {
            return false;
        };
        if expr_stmt(*split) != Some(self.control.expression())
            || !ast.statements().get(*formation).is_ok_and(|row| {
                let Statement::LocalVariable { declaration } = row.payload() else { return false; };
                ast.items().get(*declaration).is_ok_and(|item| {
                    matches!(item.payload(), Item::Variable { initializer, .. } if *initializer == self.formed.expression())
                })
            })
        { return false; }
        let Some(split) = expr(self.control.expression()) else {
            return false;
        };
        let Expression::If {
            then_branch,
            else_branch: Some(otherwise),
            ..
        } = split.payload()
        else {
            return false;
        };
        let moved = [*then_branch, *otherwise][self.absent_arm];
        if !ast.statements().get(moved).is_ok_and(|row| {
            matches!(row.payload(), Statement::Block { elements } | Statement::ControlBody { elements }
                if matches!(elements.as_slice(), [statement] if expr_stmt(*statement) == Some(self.call.expression())))
        }) || !expr(self.call.expression()).is_some_and(|row| {
            matches!(row.payload(), Expression::Call { arguments, .. }
                if matches!(arguments.as_slice(), [arg] if arg.value == self.argument.expression()))
        })
        { return false; }
        typed.call(self.call).is_some_and(|row| {
            row.expression() == self.call && row.target() == UnitCallTarget::Declaration(self.callee)
                && row.receiver().is_none() && !row.aborts() && row.result_source() == CallableResultSource::Owned
                && Some(row.return_type()) == typed.types().builtin(BuiltinType::Unit)
                && matches!(row.arguments(), [p] if p.mode() == ParameterMode::Value
                    && p.parameter_type() == self.resource && p.argument_index() == 0 && p.parameter_index() == 0)
        })
    }
}
