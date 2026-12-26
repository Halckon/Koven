//! Ordinary scalar guards with literal owned String returns.
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    ownership_checking::OwnershipBindingKind,
    parser::{BinaryOperator, Expression, LiteralKind, PrefixOperator, Statement, StringPart},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ParameterMode, UnitCallTarget,
        UnitCallableTarget, UnitTypeKind,
    },
};

use super::{Checker, RefineBody};

// Private source-matched observations of the predicates already visited by
// this family trigger. Neither another admission walk nor a changed decision.
#[cfg(test)]
macro_rules! visit {
    ($checker:expr, $label:literal, $value:expr) => {{
        let value = $value;
        crate::ssa::refine::net_guard_inner_trace::record(
            $checker.inputs.sources,
            $checker.inputs.span,
            $label,
            line!(),
            &value,
        );
        value
    }};
}
#[cfg(not(test))]
macro_rules! visit {
    ($checker:expr, $label:literal, $value:expr) => {
        $value
    };
}
#[cfg(test)]
macro_rules! option {
    ($checker:expr, $label:literal, $value:expr) => {{
        let value = $value;
        visit!($checker, $label, value.is_some());
        value
    }};
}
#[cfg(not(test))]
macro_rules! option {
    ($checker:expr, $label:literal, $value:expr) => {
        $value
    };
}

impl Checker<'_, '_> {
    /// Nominate only a sequence of normal scalar Boolean guards, each with
    /// one literal String return, followed by a literal String return.
    /// The checked signature, complete body and drop gates already ran; this
    /// is a family trigger for the existing if/return/String emitters.
    pub(in crate::ssa::refine::subset) fn guarded_literal_string_return(&self) -> bool {
        let inputs = self.inputs;
        let RefineBody::Block(body) = inputs.body else {
            #[cfg(test)]
            visit!(self, "not-block-body", true);
            return false;
        };
        if visit!(self, "no-function-item", inputs.function_item.is_none())
            || visit!(self, "has-receiver", inputs.receiver.is_some())
            || visit!(self, "has-static-self", inputs.static_self.is_some())
            || visit!(self, "has-borrow-return", inputs.borrow_return.is_some())
            || visit!(self, "has-carrier-return", inputs.carrier_return.is_some())
            || visit!(self, "has-const-owned", inputs.constant_owned.is_some())
            || visit!(self, "has-substitutions", !inputs.substitutions.is_empty())
            || visit!(self, "not-string-return", !self.string(inputs.return_type))
            || visit!(self, "empty-parameters", inputs.parameters.is_empty())
            || visit!(
                self,
                "parameter-mode-count-mismatch",
                inputs.parameters.len() != inputs.modes.len()
            )
            || !inputs
                .parameters
                .iter()
                .zip(&inputs.modes)
                .all(|(&symbol, mode)| {
                    // An unmarked scalar formal is Borrow even when Copyable.
                    // Use the existing ordinary shared input ABI only for the
                    // actual source-qualified Shared binding, never Inout.
                    visit!(
                        self,
                        "parameter-value-or-shared-mode",
                        *mode == ParameterMode::Value
                            || (*mode == ParameterMode::Borrow
                                && symbol.source_unit() == inputs.source_unit
                                && inputs.owned.binding_kind(symbol)
                                    == Some(OwnershipBindingKind::Shared))
                    ) && option!(self, "parameter-type-present", self.symbol_type(symbol))
                        .is_some_and(|ty| {
                            visit!(self, "parameter-is-scalar", self.scalar(ty))
                                && visit!(
                                    self,
                                    "parameter-is-copyable",
                                    self.copyability_of(ty) == Copyability::Copyable
                                )
                        })
                })
        {
            return false;
        }

        let ast = inputs.parsed.ast();
        let Ok(node) = ast.statements().get(body) else {
            #[cfg(test)]
            visit!(self, "body-ast-missing", true);
            return false;
        };
        let Statement::Block { elements } = node.payload() else {
            #[cfg(test)]
            visit!(self, "body-not-block-stmt", true);
            return false;
        };
        let Some((&tail, guards)) = elements.split_last() else {
            #[cfg(test)]
            visit!(self, "body-empty", true);
            return false;
        };
        if visit!(self, "empty-guard-list", guards.is_empty())
            || !visit!(
                self,
                "tail-literal-return",
                self.literal_string_guard_return(tail)
            )
        {
            return false;
        }
        guards.iter().all(|&guard| {
            let Ok(node) = ast.statements().get(guard) else {
                #[cfg(test)]
                visit!(self, "guard-statement-missing", true);
                return false;
            };
            let Statement::Expression { expression } = node.payload() else {
                #[cfg(test)]
                visit!(self, "guard-not-expression", true);
                return false;
            };
            let Ok(node) = ast.expressions().get(*expression) else {
                return false;
            };
            let Expression::If {
                condition,
                then_branch,
                else_branch: None,
                ..
            } = node.payload()
            else {
                return false;
            };
            // Use existing scalar expression rules and the actual typed
            // normal branch outcomes. No synthetic exit or cleanup witness.
            if !visit!(
                self,
                "condition-boolean-type",
                self.expression_type(*condition).is_some_and(|ty| {
                    self.kind(ty) == Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
                })
            ) || visit!(
                self,
                "condition-fallthrough",
                inputs.typed.expression_falls_through(self.id(*condition))
            ) != Some(true)
                || visit!(
                    self,
                    "condition-outcomes",
                    self.condition_outcomes(*condition)
                ) != (true, true)
                || !visit!(
                    self,
                    "condition-linear",
                    self.linear_scalar_expression(*condition)
                )
                || !visit!(
                    self,
                    "condition-closed",
                    self.closed_guard_expression(*condition, true)
                )
            {
                return false;
            }
            let Ok(arm) = ast.statements().get(*then_branch) else {
                #[cfg(test)]
                visit!(self, "arm-missing", true);
                return false;
            };
            let (Statement::Block { elements } | Statement::ControlBody { elements }) =
                arm.payload()
            else {
                return false;
            };
            matches!(elements.as_slice(), [returned] if self.literal_string_guard_return(*returned))
        })
    }

    // Closed guard grammar: read a scalar formal or literal, group, Boolean
    // negation, comparison/logical binary, or one checked ordinary scalar call.
    // A direct call can have these scalar operands, but not nested calls.
    fn closed_guard_expression(&self, expression: ExpressionId, allow_call: bool) -> bool {
        let inputs = self.inputs;
        let id = self.id(expression);
        let Some(ty) = visit!(self, "operand-type", self.expression_type(expression)) else {
            return false;
        };
        if !visit!(self, "operand-scalar", self.scalar(ty))
            || !visit!(
                self,
                "operand-copyable",
                self.copyability_of(ty) == Copyability::Copyable
            )
            || visit!(
                self,
                "operand-flow",
                inputs.typed.expression_falls_through(id)
            ) != Some(true)
        {
            return false;
        }
        let Ok(node) = inputs.parsed.ast().expressions().get(expression) else {
            return false;
        };
        match node.payload() {
            Expression::Literal(LiteralKind::Integer(_) | LiteralKind::Boolean(_)) => true,
            Expression::Name => visit!(
                self,
                "formal-name",
                self.reference(expression).is_some_and(|root| {
                    inputs.parameters.contains(&root) && self.symbol_type(root) == Some(ty)
                })
            ),
            Expression::Group { expression } => {
                self.closed_guard_expression(*expression, allow_call)
            }
            Expression::Prefix {
                operator: PrefixOperator::Not,
                operand,
                ..
            } => self.closed_guard_expression(*operand, allow_call),
            Expression::Binary {
                left,
                right,
                operator:
                    BinaryOperator::Equal
                    | BinaryOperator::NotEqual
                    | BinaryOperator::Less
                    | BinaryOperator::LessEqual
                    | BinaryOperator::Greater
                    | BinaryOperator::GreaterEqual
                    | BinaryOperator::LogicalAnd
                    | BinaryOperator::LogicalOr,
                ..
            } => {
                self.closed_guard_expression(*left, allow_call)
                    && self.closed_guard_expression(*right, allow_call)
            }
            Expression::Call { .. } if allow_call => visit!(
                self,
                "closed-direct-call",
                self.closed_guard_call(expression).is_some()
            ),
            _ => false,
        }
    }

    fn closed_guard_call(&self, expression: ExpressionId) -> Option<()> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast().expressions();
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.get(expression).ok()?.payload()
        else {
            return None;
        };
        if !type_arguments.is_empty()
            || !matches!(ast.get(*callee).ok()?.payload(), Expression::Name)
        {
            return None;
        }
        let call = self.id(expression);
        let desc = option!(self, "typed-call-present", inputs.typed.call(call))?;
        let UnitCallTarget::Declaration(target) = desc.target() else {
            return None;
        };
        if visit!(self, "typed-expression-mismatch", desc.expression() != call)
            || visit!(self, "descriptor-receiver", desc.receiver().is_some())
            || visit!(self, "abort", desc.aborts())
            || visit!(self, "prints", desc.prints_line())
            || visit!(
                self,
                "generic-call",
                !desc.instance().type_arguments().is_empty()
            )
            || visit!(
                self,
                "descriptor-owned-result",
                desc.result_source() != CallableResultSource::Owned
            )
            || visit!(
                self,
                "descriptor-bool-return",
                self.kind(desc.return_type()) != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
            )
            || visit!(
                self,
                "descriptor-return-match",
                self.expression_type(expression) != Some(desc.return_type())
            )
            || visit!(
                self,
                "call-entered",
                !inputs.owned.call_site_was_entered(call)
            )
            || visit!(
                self,
                "call-dispatch",
                inputs.owned.call_may_dispatch(call) != Some(true)
            )
        {
            return None;
        }
        let site = option!(
            self,
            "actual-call-site-present",
            inputs.source_plan.call_site(inputs.source_token, call)
        )?;
        let dispatch = option!(self, "dispatch-key-present", site.dispatch_key())?;
        if visit!(
            self,
            "dispatch-target-match",
            dispatch.target() != UnitCallableTarget::Declaration(target)
        ) || visit!(
            self,
            "dispatch-static-self",
            dispatch.static_self().is_some()
        ) || visit!(self, "dispatch-deinit", dispatch.deinit_owner().is_some())
            || visit!(
                self,
                "dispatch-generics",
                !dispatch.type_arguments().is_empty()
            )
            || visit!(
                self,
                "dispatch-callables",
                !dispatch.callable_arguments().is_empty()
            )
            || visit!(self, "dispatch-delegation", !site.delegation().is_empty())
            || visit!(
                self,
                "dispatch-function-present",
                !inputs.function_ids.contains_key(dispatch)
            )
        {
            return None;
        }
        let signature = option!(
            self,
            "target-declaration-present",
            inputs.typed.signatures().declaration(target)
        )?;
        let signature = option!(self, "target-callable-present", signature.callable())?;
        if visit!(self, "target-body", !signature.has_body())
            || visit!(self, "target-receiver", signature.receiver().is_some())
            || visit!(
                self,
                "target-extension",
                signature.extension_receiver_symbol().is_some()
            )
            || visit!(
                self,
                "target-generic",
                !signature.type_parameters().is_empty()
            )
            || visit!(
                self,
                "target-return",
                signature.return_type() != desc.return_type()
            )
            || visit!(
                self,
                "target-owned",
                signature.result_source() != CallableResultSource::Owned
            )
            || visit!(
                self,
                "argument-count",
                arguments.len() != desc.arguments().len()
            )
            || visit!(
                self,
                "formal-count",
                arguments.len() != signature.parameters().len()
            )
        {
            return None;
        }
        arguments
            .iter()
            .zip(desc.arguments())
            .zip(signature.parameters())
            .enumerate()
            .all(|(slot, ((argument, mapping), parameter))| {
                let operand = self.id(argument.value);
                visit!(self, "argument-marker", argument.mode_marker.is_none())
                    && visit!(self, "argument-named", argument.named_prefix.is_none())
                    && visit!(
                        self,
                        "mapping-argument-index",
                        mapping.argument_index() == slot
                    )
                    && visit!(
                        self,
                        "mapping-parameter-index",
                        mapping.parameter_index() == slot
                    )
                    && visit!(
                        self,
                        "mapping-value-or-borrow",
                        matches!(mapping.mode(), ParameterMode::Value | ParameterMode::Borrow)
                    )
                    && visit!(
                        self,
                        "mapping-formal-mode",
                        mapping.mode() == parameter.mode()
                    )
                    && visit!(
                        self,
                        "mapping-formal-type",
                        mapping.parameter_type() == parameter.ty()
                    )
                    && visit!(
                        self,
                        "operand-formal-type",
                        self.expression_type(argument.value) == Some(parameter.ty())
                    )
                    && visit!(self, "mapping-thread", !mapping.crosses_thread())
                    && visit!(
                        self,
                        "argument-completion",
                        inputs.owned.call_argument_completed(operand)
                    )
                    && visit!(
                        self,
                        "argument-closed",
                        self.closed_guard_expression(argument.value, false)
                    )
            })
            .then_some(())
    }

    fn literal_string_guard_return(&self, statement: StatementId) -> bool {
        let ast = self.inputs.parsed.ast();
        let Ok(statement) = ast.statements().get(statement) else {
            #[cfg(test)]
            visit!(self, "return-stmt-missing", true);
            return false;
        };
        let Statement::Expression { expression } = statement.payload() else {
            #[cfg(test)]
            visit!(self, "return-not-expression", true);
            return false;
        };
        let Ok(node) = ast.expressions().get(*expression) else {
            return false;
        };
        let Expression::Return {
            value: Some(value), ..
        } = node.payload()
        else {
            return false;
        };
        visit!(self, "return-value-type", self.expression_type(*value))
            == Some(self.inputs.return_type)
            && visit!(
                self,
                "return-expression-flow",
                self.inputs
                    .typed
                    .expression_falls_through(self.id(*expression))
            ) == Some(false)
            && visit!(
                self,
                "return-operand-flow",
                self.inputs.typed.expression_falls_through(self.id(*value))
            ) == Some(true)
            && visit!(
                self,
                "literal-string-operand",
                ast.expressions().get(*value).is_ok_and(|node| {
                    matches!(node.payload(), Expression::String { parts }
                    if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
                })
            )
    }
}
