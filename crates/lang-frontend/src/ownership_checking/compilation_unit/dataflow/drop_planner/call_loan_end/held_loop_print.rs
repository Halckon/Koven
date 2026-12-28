//! Normal child loan inside a bounded literal Array loop. The owner stays live.
use super::{DropPlanner, UnitLoanFact, ValueState};
use crate::{
    ast::StatementId,
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitIterationSourceAccess, UnitLoanTarget},
    parser::{Expression, Item, Statement, StringPart, VariableKind},
    source::Span,
    type_checking::{
        BuiltinType, ContainerConstructionKind, IterationProvider, ParameterMode,
        SequentialContainerKind, UnitSequentialIterationBinding,
    },
};
use std::collections::BTreeMap;

/// Immutable source-local index shared by nested planners.
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct HeldLiteralLocals(
    BTreeMap<UnitSymbolId, Option<Span>>,
);
impl HeldLiteralLocals {
    fn collect(checker: &super::super::Checker<'_>) -> Self {
        let ast = checker.parsed.ast();
        let mut locals = BTreeMap::new();
        for (_, item) in ast.items().iter() {
            let Item::Variable {
                kind: VariableKind::Val,
                name,
                initializer,
                ..
            } = item.payload()
            else {
                continue;
            };
            let Some(&symbol) = checker.marker_symbol(*name) else {
                continue;
            };
            let Ok(value) = ast.expressions().get(*initializer) else {
                continue;
            };
            if symbol.source_unit() == checker.source_unit
                && matches!(value.payload(),Expression::String {parts} if parts.iter().all(|p|matches!(p,StringPart::Text(_))))
            {
                locals
                    .entry(symbol)
                    .and_modify(|r| *r = None)
                    .or_insert(Some(item.span()));
            }
        }
        Self(locals)
    }
}
impl DropPlanner<'_, '_> {
    pub(super) fn retained_held_loop_print(
        &self,
        loan: &UnitLoanFact,
        root: UnitSymbolId,
        state: &ValueState,
    ) -> bool {
        let qualify = || -> Option<()> {
            let checker = self.checker;
            let typed = checker.typed;
            let [frame] = state.iterations.as_slice() else {
                return None;
            };
            let [loop_scope] = self.loop_spans.as_slice() else {
                return None;
            };
            if self.loop_boundaries.len() != 1
                || root.source_unit() != checker.source_unit
                || self.named_string_print_root(loan) != Some(root)
                || !self.liveness.expression_after[loan.call().expression().index()].contains(&root)
                || state.lambda.is_some()
                || !self.is_asap_owner(root, state)
            {
                return None;
            }
            let owner = state.values.get(state.position(root)?)?;
            if owner.symbol != root || owner.origin != owner.declaration {
                return None;
            }
            let Some(Some(formation)) = self
                .held_literal_locals
                .get_or_init(|| HeldLiteralLocals::collect(checker))
                .0
                .get(&root)
            else {
                return None;
            };
            if formation.source_id() != loop_scope.source_id()
                || formation.end() >= loop_scope.start()
                || owner.declaration.start() < formation.start()
                || owner.declaration.end() > formation.end()
            {
                return None;
            }
            let plan = checker.iterations.get(&frame.statement)?;
            let desc = plan.descriptor();
            let string = typed.types().builtin(BuiltinType::String)?;
            let UnitSequentialIterationBinding::Name(element) = desc.binding() else {
                return None;
            };
            if desc.statement() != frame.statement
                || desc.provider() != IterationProvider::Sequential(SequentialContainerKind::Array)
                || desc.element_type() != string
                || plan.source_access() != UnitIterationSourceAccess::Temporary
                || plan.source() != Some(&UnitLoanTarget::Temporary(desc.source()))
                || !frame.retained_held_print_frame(desc.source().expression(), owner.scope_depth)
                || *element == root
            {
                return None;
            }
            let ast = checker.parsed.ast();
            let loop_node = ast.statements().get(frame.statement.statement()).ok()?;
            let Statement::For { source, body, .. } = loop_node.payload() else {
                return None;
            };
            if loop_node.span() != *loop_scope || checker.unit_expression(*source) != desc.source()
            {
                return None;
            }
            let Expression::Call { arguments, .. } = ast.expressions().get(*source).ok()?.payload()
            else {
                return None;
            };
            let [literal] = arguments.as_slice() else {
                return None;
            };
            let constructor = typed.container_construction(desc.source())?;
            if constructor.kind() != ContainerConstructionKind::ListForm
                || constructor.container() != SequentialContainerKind::Array
                || constructor.parameter_modes() != [ParameterMode::Value]
                || !matches!(ast.expressions().get(literal.value).ok()?.payload(),Expression::String{parts} if parts.iter().all(|p|matches!(p,StringPart::Text(_))))
            {
                return None;
            }
            let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
                return None;
            };
            let [prefix, guard] = elements.as_slice() else {
                return None;
            };
            if !matches!(
                ast.statements().get(*prefix).ok()?.payload(),
                Statement::LocalVariable { .. }
            ) {
                return None;
            }
            let stmt_expr =
                |statement: StatementId| match ast.statements().get(statement).ok()?.payload() {
                    Statement::Expression { expression } => Some(*expression),
                    _ => None,
                };
            let Expression::If {
                condition,
                then_branch,
                else_branch: None,
                ..
            } = ast.expressions().get(stmt_expr(*guard)?).ok()?.payload()
            else {
                return None;
            };
            if typed.expression_type(checker.unit_expression(*condition))
                != typed.types().builtin(BuiltinType::Boolean)
            {
                return None;
            }
            let Statement::ControlBody { elements } =
                ast.statements().get(*then_branch).ok()?.payload()
            else {
                return None;
            };
            let [first, second] = elements.as_slice() else {
                return None;
            };
            let first = stmt_expr(*first)?;
            let second = stmt_expr(*second)?;
            // Identify the actual pending held loan by source-qualified call ID.
            // Either position is legal, but the other must be the distinct
            // provider element print; no new loan retirement is inferred.
            let provider_call = match (
                checker.unit_expression(first) == loan.call(),
                checker.unit_expression(second) == loan.call(),
            ) {
                (true, false) => second,
                (false, true) => first,
                _ => return None,
            };
            let Expression::Call { arguments, .. } =
                ast.expressions().get(provider_call).ok()?.payload()
            else {
                return None;
            };
            let [arg] = arguments.as_slice() else {
                return None;
            };
            let operand = ast.expressions().get(arg.value).ok()?;
            if !matches!(operand.payload(), Expression::Name)
                || checker.reference_symbol(operand.span()) != Some(*element)
                || !typed
                    .call(checker.unit_expression(provider_call))
                    .is_some_and(|call| call.prints_line() && !call.aborts())
            {
                return None;
            }
            Some(())
        };
        qualify().is_some()
    }
}
