//! Authenticated direct borrowed String forwarding in an ordinary scalar while body.
use super::super::source_function_identity::source_function_item;
use super::{Checker, RefineBody, ScalarBodyContext};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{LoanKind, OwnershipBindingKind, UnitLoanTarget},
    parser::{Expression, Statement},
    source::Span,
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode, UnitCallTarget,
        UnitCallableTarget,
    },
};

#[cfg(test)]
macro_rules! stage {
    ($inputs:expr, $name:expr, $($detail:tt)*) => {
        super::super::trim_gate_probe::inner_stage($inputs, $name, format_args!($($detail)*))
    };
}

pub(super) type SharedLoop<'a> = (UnitSymbolId, &'a std::cell::Cell<bool>, Span);

impl Checker<'_, '_> {
    pub(super) fn shared_string_scalar_loop(&self) -> bool {
        self.shared_string_scalar_loop_root()
            .is_some_and(|(root, body, loop_span)| {
                let seen = std::cell::Cell::new(false);
                #[cfg(test)]
                stage!(
                    self.inputs,
                    "body-entry",
                    "root={root:?} body={body:?} loop={loop_span:?}"
                );
                let body_ok = self.linear_scalar_statement_with_string(
                    body,
                    ScalarBodyContext::SharedLoop((root, &seen, loop_span)),
                );
                let accepted = body_ok && seen.get();
                #[cfg(test)]
                stage!(
                    self.inputs,
                    "body-result",
                    "statement={body_ok} accepted={accepted}"
                );
                accepted
            })
    }

    fn shared_string_scalar_loop_root(
        &self,
    ) -> Option<(UnitSymbolId, lang_frontend::ast::StatementId, Span)> {
        let inputs = self.inputs;
        #[cfg(test)]
        stage!(
            inputs,
            "root-entry",
            "body={:?} parameters={:?} modes={:?} result={:?}",
            inputs.body,
            inputs.parameters,
            inputs.modes,
            inputs.return_type
        );
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || inputs.return_type != int
            || !matches!(inputs.parameters.len(), 2 | 3)
            || inputs.parameters.len() != inputs.modes.len()
        {
            return None;
        }
        #[cfg(test)]
        stage!(
            inputs,
            "root-formal",
            "body={body:?} string={string:?} int={int:?}"
        );
        let (&root, scalars) = inputs.parameters.split_first()?;
        if inputs.modes[0] != ParameterMode::Borrow
            || inputs.typed.symbol_type(root) != Some(string)
            || inputs.owned.binding_kind(root) != Some(OwnershipBindingKind::Shared)
            || root.source_unit() != inputs.source_unit
            || !scalars
                .iter()
                .zip(&inputs.modes[1..])
                .all(|(&symbol, mode)| {
                    symbol.source_unit() == inputs.source_unit
                        && inputs.typed.symbol_type(symbol) == Some(int)
                        && matches!(mode, ParameterMode::Value | ParameterMode::Borrow)
                })
        {
            return None;
        }
        #[cfg(test)]
        stage!(
            inputs,
            "root-source-key",
            "token={:?} unit={:?}",
            inputs.source_token,
            inputs.source_unit
        );
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(caller) = key.target() else {
            return None;
        };
        let record = inputs
            .names
            .names()
            .index()
            .declarations()
            .get(caller.index())?;
        #[cfg(test)]
        stage!(
            inputs,
            "root-source-record",
            "key={key:?} caller={caller:?} record-id={:?} record-unit={:?} record-root={:?} function-item={:?}",
            record.id(),
            record.source_unit(),
            record.root(),
            inputs.function_item
        );
        if record.id() != caller
            || record.source_unit() != inputs.source_unit
            || record.kind() != lang_frontend::name_resolution::SymbolKind::Function
            || record.name_span().source_id() != inputs.parsed.source_id()
            || key.static_self().is_some()
            || key.deinit_owner().is_some()
            || !key.type_arguments().is_empty()
            || !key.callable_arguments().is_empty()
        {
            return None;
        }
        let function_item = inputs.function_item?;
        let source_extension = source_function_item(
            inputs.parsed,
            record.root(),
            record.name_span(),
            function_item,
            &RefineBody::Block(body),
        )?;
        #[cfg(test)]
        stage!(
            inputs,
            "root-source-function",
            "item={function_item:?} body={body:?} extension={source_extension}"
        );
        if source_extension {
            return None;
        }
        #[cfg(test)]
        stage!(inputs, "root-signature", "caller={caller:?}");
        let sig = inputs.typed.signatures().declaration(caller)?.callable()?;
        #[cfg(test)]
        stage!(inputs, "root-signature-actual", "{sig:?}");
        if !sig.has_body()
            || sig.target() != key.target()
            || sig.name_span() != record.name_span()
            || sig.receiver().is_some()
            || sig.extension_receiver_symbol().is_some()
            || !sig.type_parameters().is_empty()
            || sig.return_type() != int
            || sig.result_source() != CallableResultSource::Owned
            || sig.parameters().len() != inputs.parameters.len()
            || !sig
                .parameters()
                .iter()
                .zip(inputs.parameters.iter().zip(&inputs.modes))
                .all(|(p, (&symbol, &mode))| {
                    p.symbol() == Some(symbol)
                        && p.mode() == mode
                        && inputs.typed.symbol_type(symbol) == Some(p.ty())
                })
        {
            return None;
        }
        #[cfg(test)]
        stage!(inputs, "root-loop", "body={body:?}");
        let ast = inputs.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let mut loops = elements.iter().filter_map(|&statement| {
            let node = ast.statements().get(statement).ok()?;
            matches!(node.payload(), Statement::While { .. }).then_some(node.span())
        });
        let loop_span = loops.next()?;
        let single = loops.next().is_none();
        #[cfg(test)]
        stage!(
            inputs,
            "root-loop-actual",
            "span={loop_span:?} single={single}"
        );
        single.then_some((root, body, loop_span))
    }

    pub(super) fn shared_string_scalar_loop_call(
        &self,
        expression: ExpressionId,
        (root, seen, loop_span): SharedLoop<'_>,
    ) -> bool {
        let accepted = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .is_ok_and(|node| {
                let span = node.span();
                span.source_id() == loop_span.source_id()
                    && loop_span.start() <= span.start()
                    && span.end() <= loop_span.end()
            })
            && self
                .checked_shared_string_scalar_loop_call(expression, root)
                .is_some();
        #[cfg(test)]
        stage!(
            self.inputs,
            "call-result",
            "expression={expression:?} root={root:?} accepted={accepted}"
        );
        if accepted {
            seen.set(true);
        }
        accepted
    }

    fn checked_shared_string_scalar_loop_call(
        &self,
        expression: ExpressionId,
        root: UnitSymbolId,
    ) -> Option<()> {
        let inputs = self.inputs;
        #[cfg(test)]
        stage!(
            inputs,
            "call-entry",
            "expression={expression:?} root={root:?}"
        );
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let boolean = inputs.typed.types().builtin(BuiltinType::Boolean)?;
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
        #[cfg(test)]
        stage!(
            inputs,
            "call-arguments",
            "expression={expression:?} arguments={arguments:?}"
        );
        let (first, rest) = arguments.split_first()?;
        if !type_arguments.is_empty()
            || !matches!(ast.get(*callee).ok()?.payload(), Expression::Name)
            || !matches!(rest.len(), 1 | 2)
            || arguments
                .iter()
                .any(|a| a.mode_marker.is_some() || a.named_prefix.is_some())
            || !matches!(ast.get(first.value).ok()?.payload(), Expression::Name)
            || self.reference(first.value) != Some(root)
            || !self.borrowed_move_only_name(first.value, string)
            || !rest.iter().all(|a| {
                self.expression_type(a.value) == Some(int)
                    && ast.get(a.value).is_ok_and(|n| {
                        matches!(n.payload(), Expression::Name | Expression::Literal(_))
                    })
            })
        {
            return None;
        }
        let call = self.id(expression);
        #[cfg(test)]
        stage!(inputs, "call-descriptor", "call={call:?}");
        let descriptor = inputs.typed.call(call)?;
        #[cfg(test)]
        stage!(inputs, "call-descriptor-actual", "{descriptor:?}");
        let UnitCallTarget::Declaration(target) = descriptor.target() else {
            return None;
        };
        if descriptor.expression() != call
            || descriptor.receiver().is_some()
            || descriptor.aborts()
            || descriptor.prints_line()
            || descriptor.text_primitive().is_some()
            || !descriptor.instance().type_arguments().is_empty()
            || descriptor.result_source() != CallableResultSource::Owned
            || ![int, boolean].contains(&descriptor.return_type())
            || self.expression_type(expression) != Some(descriptor.return_type())
            || inputs.typed.expression_falls_through(call) != Some(true)
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || descriptor.arguments().len() != arguments.len()
        {
            return None;
        }
        #[cfg(test)]
        stage!(inputs, "call-dispatch", "call={call:?} target={target:?}");
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let dispatch = site.dispatch_key()?;
        #[cfg(test)]
        stage!(inputs, "call-dispatch-actual", "dispatch={dispatch:?}");
        if dispatch.target() != UnitCallableTarget::Declaration(target)
            || dispatch.static_self().is_some()
            || dispatch.deinit_owner().is_some()
            || !dispatch.type_arguments().is_empty()
            || !dispatch.callable_arguments().is_empty()
            || !site.delegation().is_empty()
            || !inputs.function_ids.contains_key(dispatch)
        {
            return None;
        }
        #[cfg(test)]
        stage!(inputs, "call-signature", "target={target:?}");
        let sig = inputs.typed.signatures().declaration(target)?.callable()?;
        #[cfg(test)]
        stage!(inputs, "call-signature-actual", "{sig:?}");
        if !sig.has_body()
            || sig.receiver().is_some()
            || sig.extension_receiver_symbol().is_some()
            || !sig.type_parameters().is_empty()
            || sig.return_type() != descriptor.return_type()
            || sig.result_source() != CallableResultSource::Owned
            || sig.parameters().len() != arguments.len()
        {
            return None;
        }
        for (slot, (argument, (mapping, formal))) in arguments
            .iter()
            .zip(descriptor.arguments().iter().zip(sig.parameters()))
            .enumerate()
        {
            let operand = self.id(argument.value);
            #[cfg(test)]
            stage!(
                inputs,
                "call-slot",
                "slot={slot} operand={operand:?} mapping={mapping:?} formal={formal:?}"
            );
            let expected = if slot == 0 { string } else { int };
            if mapping.argument_index() != slot
                || mapping.parameter_index() != slot
                || mapping.parameter_type() != expected
                || formal.ty() != expected
                || mapping.mode() != formal.mode()
                || mapping.crosses_thread()
                || !inputs.owned.call_argument_completed(operand)
                || inputs.typed.expression_falls_through(operand) != Some(true)
                || (slot == 0
                    && (mapping.mode() != ParameterMode::Borrow
                        || mapping.category() != ExpressionCategory::Place
                        || inputs.typed.expression_category(operand)
                            != Some(ExpressionCategory::Place)))
                || (slot != 0
                    && !matches!(mapping.mode(), ParameterMode::Borrow | ParameterMode::Value))
            {
                return None;
            }
        }
        #[cfg(test)]
        stage!(inputs, "call-exact-loan", "call={call:?} root={root:?}");
        let loan =
            inputs
                .drop_index?
                .exact_call_loan(call, self.id(first.value), inputs.owned.loans())?;
        #[cfg(test)]
        stage!(inputs, "call-exact-loan-actual", "{loan:?}");
        (loan.kind()==LoanKind::Shared && matches!(loan.target(),UnitLoanTarget::Place(place) if place.root()==root && place.is_root())).then_some(())
    }
}
