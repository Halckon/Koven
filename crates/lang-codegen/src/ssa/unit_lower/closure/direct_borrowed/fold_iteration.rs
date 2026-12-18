//! Consume sibling iteration facts only on the existing direct Fold forwarding route.
use super::*;
use crate::ssa::unit_lower::{
    FunctionPlanBody, planned_body::PlannedBodyContext, symbol_references,
};
use lang_frontend::{
    ownership_checking::{
        MixedLoopFacts, UnitIterationSourceAccess, UnitLoanTarget, UnitLoweringFacts,
    },
    parser::{AssignmentOperator, ForBinding, Item, Statement, SyntaxAst, VariableKind},
    type_checking::{UnitCallTarget, UnitCallableTarget, UnitItemId, UnitStatementId},
};

/// One exact original helper; never a Unit-wide ownership provider.
pub(in crate::ssa::unit_lower) struct FoldCompanion<'a> {
    function: FunctionId,
    key: UnitFunctionInstanceKey,
    token: SourceToken,
    owner: UnitItemId,
    root: UnitSymbolId,
    provider: UnitStatementId,
    span: Span,
    pub(super) facts: MixedLoopFacts<'a>,
}

impl FoldCompanion<'_> {
    pub(in crate::ssa::unit_lower) fn function(&self) -> FunctionId {
        self.function
    }

    pub(in crate::ssa::unit_lower) fn span(&self) -> Span {
        self.span
    }

    /// Each site has already proved its private hop. Only the ordinary helper
    /// may share one companion, and only for the very same checked provider.
    pub(in crate::ssa::unit_lower) fn same_helper(&self, other: &Self) -> bool {
        self.function == other.function
            && self.key == other.key
            && self.token == other.token
            && self.owner == other.owner
            && self.root == other.root
            && self.provider == other.provider
            && self.span == other.span
            && self
                .facts
                .iteration(self.provider)
                .zip(other.facts.iteration(other.provider))
                .is_some_and(|(left, right)| std::ptr::eq(left, right))
    }

    pub(in crate::ssa::unit_lower) fn for_plan(
        &self,
        plan: &FunctionPlan,
    ) -> Option<&dyn UnitLoweringFacts> {
        (plan.id == self.function
            && plan.instance.key() == &self.key
            && plan.instance.source_token() == self.token
            && UnitItemId::new(plan.instance.source_unit(), plan.function_item) == self.owner
            && plan.receiver.is_none()
            && plan.parameter_symbols.first() == Some(&self.root))
        .then_some(&self.facts)
        .map(|facts| facts as &dyn UnitLoweringFacts)
    }
}

pub(super) fn facts<'a>(
    context: &PlannedBodyContext<'a>,
    proof: &BorrowedCallbackCustody,
    outer: &FunctionPlan,
    helper: &FunctionPlan,
    call: UnitExpressionId,
) -> Option<FoldCompanion<'a>> {
    let selected = context.mixed_loop?;
    let [hop] = proof.forwards.as_slice() else {
        return None;
    };
    let source = helper.instance.source_unit();
    let key = helper.instance.key();
    let UnitCallableTarget::Declaration(declaration) = hop.target else {
        return None;
    };
    let signature =
        crate::ssa::unit_plan::unit_callable_signature(context.typed, proof.worker.target())?;
    let extension = signature.trusted_extension()?;
    let receiver = signature.extension_receiver_symbol()?;
    let [initial, callback] = signature.parameters() else {
        return None;
    };
    let initial_slot = initial.symbol()?;
    let callable_slot = callback.symbol()?;
    let outer_token = outer.instance.source_token();
    let route = context.source_plan.call_site(outer_token, call)?;
    if outer.instance.key() != &proof.worker
        || context.source_plan.source(outer_token) != Some(&proof.worker)
        || extension.source() != outer.instance.span().source_id()
        || extension.callable() != proof.worker.target()
        || outer.instance.source_unit() != source
        || call.source_unit() != source
        || outer.parameter_symbols != [receiver, initial_slot, callable_slot]
        || initial.mode() != ParameterMode::Value
        || callback.mode() != ParameterMode::Borrow
        || proof.extension != Some(receiver)
        || proof.parameter_index != 2
        || proof.formal != callable_slot
        || !proof.invokes.is_empty()
        || hop.call != call
        || hop.argument_index != 2
        || hop.parameter_index != 2
        || !hop.forwards.is_empty()
        || hop.invokes.len() != 1
        || key.target() != hop.target
        || context.source_plan.source(helper.instance.source_token()) != Some(key)
        || route.dispatch_key() != Some(key)
        || !route.delegation().is_empty()
        || helper.parameter_symbols.len() != 3
        || helper.parameter_symbols[2] != hop.formal
    {
        return None;
    }
    let FunctionPlanBody::Expression(outer_body) = &outer.body else {
        return None;
    };
    let FunctionPlanBody::Block(helper_body) = &helper.body else {
        return None;
    };
    if call.expression() != *outer_body {
        return None;
    }
    let typed_call = context.typed.call(call)?;
    if typed_call.target() != UnitCallTarget::Declaration(declaration)
        || typed_call.receiver().is_some()
        || typed_call.aborts()
        || context.owned.call_may_dispatch(call) != Some(true)
        || typed_call.arguments().len() != 3
        || !typed_call
            .arguments()
            .iter()
            .enumerate()
            .all(|(index, arg)| {
                !arg.crosses_thread()
                    && arg.argument_index() == index
                    && arg.parameter_index() == index
                    && arg.mode()
                        == [
                            ParameterMode::Borrow,
                            ParameterMode::Value,
                            ParameterMode::Borrow,
                        ][index]
            })
    {
        return None;
    }
    let parsed = context.parsed_by_source.get(source.index())?;
    let expressions = parsed.ast().expressions();
    let Expression::Call { arguments, .. } = expressions.get(*outer_body).ok()?.payload() else {
        return None;
    };
    let [this, init, operation] = arguments.as_slice() else {
        return None;
    };
    let refs = symbol_references(context.names, source, Namespace::Value);
    for (idx, (arg, expected)) in [this, init, operation]
        .into_iter()
        .zip([receiver, initial_slot, callable_slot])
        .enumerate()
    {
        let node = expressions.get(arg.value).ok()?;
        if arg.named_prefix.is_some()
            || arg.mode_marker.is_some()
            || !context
                .owned
                .call_argument_completed(UnitExpressionId::new(source, arg.value))
            || (if idx == 0 {
                !matches!(node.payload(), Expression::This)
            } else {
                !matches!(node.payload(), Expression::Name)
            })
            || refs.get(&(node.span().start(), node.span().end())) != Some(&expected)
        {
            return None;
        }
    }
    let invocation = hop.invokes.iter().next()?;
    if invocation.source_unit() != source {
        return None;
    }
    let statement = flat_fold_statement(parsed.ast(), *helper_body, invocation.expression())?;
    let helper_signature =
        crate::ssa::unit_plan::unit_callable_signature(context.typed, key.target())?;
    let [source_formal, _, _] = helper_signature.parameters() else {
        return None;
    };
    let root = source_formal.symbol()?;
    let owner = UnitItemId::new(source, helper.function_item);
    let provider = UnitStatementId::new(source, statement);
    if helper_signature.receiver().is_some()
        || source_formal.mode() != ParameterMode::Borrow
        || helper.parameter_symbols.first() != Some(&root)
        || context.owned.iteration(provider).is_some()
    {
        return None;
    }
    let facts = selected.private_list_hop(
        context.owned,
        context.typed,
        owner,
        declaration,
        call,
        provider,
    )?;
    let plan = facts.iteration(provider)?;
    let descriptor = plan.descriptor();
    let Statement::For {
        source: operand, ..
    } = parsed.ast().statements().get(statement).ok()?.payload()
    else {
        return None;
    };
    let operand_node = expressions.get(*operand).ok()?;
    let span = operand_node.span();
    if descriptor.source() != UnitExpressionId::new(source, *operand)
        || descriptor.source_type() != source_formal.ty()
        || refs.get(&(span.start(), span.end())) != Some(&root)
        || plan.source_access() != UnitIterationSourceAccess::Shared
        || !matches!(plan.source(), Some(UnitLoanTarget::Place(place))
            if place.is_root() && place.root() == root)
    {
        return None;
    }
    Some(FoldCompanion {
        function: helper.id,
        key: key.clone(),
        token: helper.instance.source_token(),
        owner,
        root,
        provider,
        span: helper.instance.span(),
        facts,
    })
}

// The one-provider view suppresses all unrelated iteration queries. Only the
// flat accumulator spine can use it; even a nested Map loop is outside the lane.
fn flat_fold_statement(
    ast: &SyntaxAst,
    body: StatementId,
    invocation: ExpressionId,
) -> Option<StatementId> {
    let statements = ast.statements();
    let expressions = ast.expressions();
    let Statement::Block { elements } = statements.get(body).ok()?.payload() else {
        return None;
    };
    let [initial, provider, tail] = elements.as_slice() else {
        return None;
    };
    let is_name = |id| {
        expressions
            .get(id)
            .is_ok_and(|node| matches!(node.payload(), Expression::Name))
    };
    let Statement::LocalVariable { declaration } = statements.get(*initial).ok()?.payload() else {
        return None;
    };
    let Item::Variable {
        kind: VariableKind::Var,
        initializer,
        ..
    } = ast.items().get(*declaration).ok()?.payload()
    else {
        return None;
    };
    let Statement::For {
        binding: ForBinding::Name(_),
        source,
        body,
        ..
    } = statements.get(*provider).ok()?.payload()
    else {
        return None;
    };
    let Statement::Block { elements: steps } = statements.get(*body).ok()?.payload() else {
        return None;
    };
    let [step] = steps.as_slice() else {
        return None;
    };
    let Statement::Expression { expression: update } = statements.get(*step).ok()?.payload() else {
        return None;
    };
    let Expression::Assignment {
        target,
        operator: AssignmentOperator::Assign,
        value,
        ..
    } = expressions.get(*update).ok()?.payload()
    else {
        return None;
    };
    let Expression::Call {
        callee, arguments, ..
    } = expressions.get(invocation).ok()?.payload()
    else {
        return None;
    };
    let [accumulator, element] = arguments.as_slice() else {
        return None;
    };
    let Statement::Expression {
        expression: returned,
    } = statements.get(*tail).ok()?.payload()
    else {
        return None;
    };
    let Expression::Return {
        value: Some(result),
        ..
    } = expressions.get(*returned).ok()?.payload()
    else {
        return None;
    };
    (*value == invocation
        && [
            *initializer,
            *source,
            *target,
            *callee,
            accumulator.value,
            element.value,
            *result,
        ]
        .into_iter()
        .all(is_name))
    .then_some(*provider)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lang_frontend::{
        lexer::lex,
        parser::{FunctionBody, FunctionForm, parse_file},
        source::SourceMap,
    };

    #[test]
    fn private_fold_iteration_refuses_nested_map_provider() {
        let fold = "accumulator = operation(accumulator, element)";
        for (steps, admissible) in [
            (fold.to_owned(), true),
            (
                format!("{fold}\nfor ((key, value) in extras) {{ key }}"),
                false,
            ),
        ] {
            let code = format!(
                "fun helper(source: List<Int>, extras: Map<Int, Int>, initial: Int, operation: (Int, Int) -> Int): Int {{\nvar accumulator = initial\nfor (element in source) {{\n{steps}\n}}\nreturn accumulator\n}}"
            );
            let mut sources = SourceMap::new();
            let source = sources.add_source("private_fold.ko", code).unwrap();
            let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
            assert!(parsed.diagnostics().is_empty());
            let ast = parsed.ast();
            let Item::Function {
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Block(body),
                        ..
                    },
                ..
            } = ast.items().get(parsed.roots()[0]).unwrap().payload()
            else {
                panic!("expected helper block");
            };
            let calls = ast
                .expressions()
                .iter()
                .filter_map(|(id, node)| {
                    matches!(node.payload(), Expression::Call { .. }).then_some(id)
                })
                .collect::<Vec<_>>();
            let [call] = calls.as_slice() else {
                panic!("expected exactly one callback invocation");
            };
            assert_eq!(flat_fold_statement(ast, *body, *call).is_some(), admissible);
        }
    }
}
