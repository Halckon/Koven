//! First checked Copy field read through a named owned List element.
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::SymbolKind,
    parser::{BinaryOperator, Expression, Item, Statement, VariableKind},
    source::Span,
    type_checking::{
        BuiltinType, Copyability, UnitAggregateProjectionReceiver, UnitElementPlaceDescriptor,
    },
};

use super::{AccessKind, Checker, Flows, OwnershipCheckingError, State, UnitOwnershipPlace};

impl Checker<'_> {
    pub(super) fn indexed_copy_use(
        &self,
        body: StatementId,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        if self.current_receiver.is_some() {
            return Ok(None);
        }
        let ast = self.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(body)?.payload() else {
            return Ok(None);
        };
        let expr = ast.expressions();
        let (declared, returned) = match elements.as_slice() {
            [returned] => (None, *returned),
            [local, returned] => {
                let Statement::LocalVariable { declaration } =
                    ast.statements().get(*local)?.payload()
                else {
                    return Ok(None);
                };
                (Some(*declaration), *returned)
            }
            _ => return Ok(None),
        };
        let Statement::Expression { expression } = ast.statements().get(returned)?.payload() else {
            return Ok(None);
        };
        let Expression::Return {
            value: Some(value), ..
        } = expr.get(*expression)?.payload()
        else {
            return Ok(None);
        };
        let Some(local) = declared else {
            return Ok(Some(*value));
        };

        // Only an exact Copy Int value and its immediate scalar return can
        // outlive the checked element. Do not keep a loan in the local state.
        let Item::Variable {
            kind: VariableKind::Val,
            name,
            initializer,
            ..
        } = ast.items().get(local)?.payload()
        else {
            return Ok(None);
        };
        let (Some(&symbol), Some(int)) = (
            self.marker_symbol(*name),
            self.typed.types().builtin(BuiltinType::Int),
        ) else {
            return Ok(None);
        };
        if self.typed.symbol_type(symbol) != Some(int)
            || self
                .typed
                .expression_type(self.unit_expression(*initializer))
                != Some(int)
            || self.typed.expression_type(self.unit_expression(*value)) != Some(int)
        {
            return Ok(None);
        }
        let read = match expr.get(*value)?.payload() {
            Expression::Name => *value,
            Expression::Binary {
                left,
                operator: BinaryOperator::Add,
                right,
                ..
            } if self.typed.expression_type(self.unit_expression(*right)) == Some(int)
                && matches!(expr.get(*right)?.payload(), Expression::Literal(_)) =>
            {
                *left
            }
            _ => return Ok(None),
        };
        let node = expr.get(read)?;
        Ok((matches!(node.payload(), Expression::Name)
            && self.reference_symbol(node.span()) == Some(symbol))
        .then_some(*initializer))
    }

    pub(super) fn indexed_copy_field(
        &self,
        member: ExpressionId,
        receiver: ExpressionId,
        state: &State,
    ) -> Result<Option<(UnitElementPlaceDescriptor, UnitOwnershipPlace)>, OwnershipCheckingError>
    {
        use UnitAggregateProjectionReceiver::Expression as Receiver;
        let ast = self.parsed.ast().expressions();
        let Some((descriptor, intermediate, projection)) = self
            .typed
            .bounded_indexed_copy_field_path(self.unit_expression(member))
        else {
            return Ok(None);
        };
        let element_expr = descriptor.expression().expression();
        let Some(int) = self.typed.types().builtin(BuiltinType::Int) else {
            return Ok(None);
        };
        if projection.receiver() != Receiver(self.unit_expression(receiver))
            || !matches!(ast.get(element_expr)?.payload(), Expression::Index { .. })
            || intermediate.is_some()
                != matches!(ast.get(receiver)?.payload(), Expression::Member { .. })
            || self.qualified_element_address(element_expr)? != Some(descriptor)
            || self.typed.copyability(int) != Copyability::Copyable
        {
            return Ok(None);
        }
        let root_expr = descriptor.receiver().expression();
        let index_expr = descriptor.index().expression();
        let root_node = ast.get(root_expr)?;
        if !matches!(root_node.payload(), Expression::Name) {
            return Ok(None);
        }
        // No model flattens the field after the index: protect the whole
        // checked element against conflicts while reading its exact typed path.
        let Some(element) = self.place(element_expr)? else {
            return Ok(None);
        };
        let root = element.root();
        if self.reference_symbol(root_node.span()) != Some(root)
            || self.symbol_kind(root) != Some(SymbolKind::ValueParameter)
            || state.non_owning.contains_key(&root)
            || !self.is_move_only_variable(root)
            || self
                .typed
                .symbol_type(root)
                .and_then(|ty| self.typed.is_resource_type(ty))
                != Some(false)
        {
            return Ok(None);
        }
        let index_node = ast.get(index_expr)?;
        let int_parameter = |expression| -> Result<bool, OwnershipCheckingError> {
            let node = ast.get(expression)?;
            Ok(matches!(node.payload(), Expression::Name)
                && self.typed.expression_type(self.unit_expression(expression)) == Some(int)
                && self.reference_symbol(node.span()).is_some_and(|symbol| {
                    self.symbol_kind(symbol) == Some(SymbolKind::ValueParameter)
                }))
        };
        if self.typed.expression_type(descriptor.index()) != Some(int)
            || !match index_node.payload() {
                Expression::Literal(_) => true,
                Expression::Name => int_parameter(index_expr)?,
                // Only ordinary checked Int addition. The two inputs are effect-free
                // leaf reads. The existing traversal checks each on its normal edge;
                // the existing SSA checked-expression receipt owns the overflow edge.
                Expression::Binary {
                    left,
                    operator: BinaryOperator::Add,
                    right,
                    ..
                } => {
                    int_parameter(*left)?
                        && self.typed.expression_type(self.unit_expression(*right)) == Some(int)
                        && matches!(ast.get(*right)?.payload(), Expression::Literal(_))
                }
                _ => false,
            }
        {
            return Ok(None);
        }
        Ok(Some((descriptor, element)))
    }

    pub(super) fn check_indexed_copy_field(
        &mut self,
        member: ExpressionId,
        span: Span,
        address: UnitElementPlaceDescriptor,
        element: UnitOwnershipPlace,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let diagnostic_count = self.diagnostics.len();
        let mut flows = self.evaluate_element_address(address, state)?;
        let member = self.unit_expression(member);
        if self.diagnostics.len() == diagnostic_count
            && let Some(state) = flows.next.as_mut()
            && self.access_place(&element, AccessKind::Read, span, None, state)?
        {
            if self
                .indexed_copy_reads
                .insert(member, element.root())
                .is_some()
            {
                self.indexed_copy_reads.remove(&member);
                self.checker_deferred
                    .push(super::super::UnitOwnershipDeferredFact::new(
                        member,
                        crate::ownership_checking::OwnershipDeferredReason::IndexPlace,
                    ));
            }
        }
        Ok(flows)
    }
}
