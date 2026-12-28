//! Finite ordinary forwarding of two separately checked imported String uses to a
//! direct scalar-returning callable. No name- or library-specific admission.
use super::source_function_identity::source_function_item;
use super::*;
use lang_frontend::{
    ownership_checking::{LoanKind, OwnershipBindingKind, UnitDropPoint, UnitLoanTarget},
    parser::IntegerLiteralKind,
    type_checking::{CallableResultSource, ExpressionCategory, UnitCallableTarget, UnitItemId},
};

#[cfg(test)]
fn original_text_forward(inputs: &RefineInputs<'_>) -> bool {
    [Some(inputs.span), inputs.scope_span()]
        .into_iter()
        .flatten()
        .any(|scope| {
            matches!((scope.start(), scope.end()), (3108, 3187) | (3189, 3274))
                && inputs.sources.source_text(scope.source_id())
                    == Ok(include_str!(concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/../lang-std/koven/text/text.ko"
                    )))
        })
}

impl Checker<'_, '_> {
    /// Admit the already checked ordinary expression builder for a body
    /// returning the call's Int, or comparing that Int with a signed literal.
    /// The normal signature/body/drop checks still run before this trigger.
    pub(super) fn shared_string_scalar_forward(&self) -> Option<()> {
        let inputs = self.inputs;
        // Observe only visited stages of the genuine nomination, never rerun it.
        #[cfg(test)]
        let traced = original_text_forward(inputs);
        #[cfg(test)]
        macro_rules! stage {
            ($($detail:tt)*) => {
                if traced {
                    eprintln!("canonical-text-forward-nomination {:?} {}", inputs.span, format_args!($($detail)*));
                }
            };
        }
        #[cfg(test)]
        stage!(
            "entry params={:?} modes={:?} receiver={:?} return={:?} static_self={} borrow_return={} carrier_return={} substitutions={}",
            inputs
                .parameters
                .iter()
                .map(|&id| (
                    id,
                    inputs.typed.symbol_type(id),
                    inputs.owned.binding_kind(id)
                ))
                .collect::<Vec<_>>(),
            inputs.modes,
            inputs.receiver.map(|r| (r.ty, r.mode)),
            inputs.return_type,
            inputs.static_self.is_some(),
            inputs.borrow_return.is_some(),
            inputs.carrier_return.is_some(),
            inputs.substitutions.len()
        );
        let RefineBody::Expression(body) = inputs.body else {
            return None;
        };
        let [first, second] = inputs.parameters.as_slice() else {
            return None;
        };
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let boolean = inputs.typed.types().builtin(BuiltinType::Boolean)?;
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        if first == second
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || inputs.modes.as_slice() != [ParameterMode::Borrow, ParameterMode::Borrow]
            || ![*first, *second].into_iter().all(|root| {
                root.source_unit() == inputs.source_unit
                    && inputs.typed.symbol_type(root) == Some(string)
                    && inputs.owned.binding_kind(root) == Some(OwnershipBindingKind::Shared)
            })
        {
            return None;
        }
        #[cfg(test)]
        stage!("source-key");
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
            "source-key actual key={key:?} caller={caller:?} record-id={:?} record-source={:?} source={:?} root={:?} function-item={:?}",
            record.id(),
            record.source_unit(),
            inputs.source_unit,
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
            &RefineBody::Expression(body),
        )?;
        #[cfg(test)]
        stage!("source-signature");
        let sig = inputs.typed.signatures().declaration(caller)?.callable()?;
        #[cfg(test)]
        stage!("source-signature actual {sig:?}");
        if !sig.has_body()
            || sig.target() != key.target()
            || sig.name_span() != record.name_span()
            || source_extension != sig.extension_receiver_symbol().is_some()
            || !sig.type_parameters().is_empty()
            || sig.return_type() != inputs.return_type
            || sig.result_source() != CallableResultSource::Owned
        {
            return None;
        }
        // Either two ordinary formals or one existing, authenticated
        // Borrow extension receiver plus one ordinary formal. The latter
        // uses the same physical parameter slots as the former.
        #[cfg(test)]
        stage!("formal-layout");
        let ordinary: Vec<_> = sig
            .parameters()
            .iter()
            .map(|p| Some((p.symbol()?, p.ty(), p.mode())))
            .collect::<Option<_>>()?;
        let receiver = sig.extension_receiver_symbol();
        let ordinary_ok = match receiver {
            None => {
                sig.receiver().is_none()
                    && ordinary.as_slice()
                        == [
                            (*first, string, ParameterMode::Borrow),
                            (*second, string, ParameterMode::Borrow),
                        ]
            }
            Some(symbol) => {
                symbol == *first
                    && sig
                        .receiver()
                        .is_some_and(|r| r.ty() == string && r.mode() == ParameterMode::Borrow)
                    && ordinary.as_slice() == [(*second, string, ParameterMode::Borrow)]
            }
        };
        #[cfg(test)]
        stage!(
            "formal-layout actual receiver={receiver:?} ordinary={ordinary:?} accepted={ordinary_ok}"
        );
        if !ordinary_ok {
            return None;
        }
        #[cfg(test)]
        stage!("body-shape-and-cleanup");
        let ast = inputs.parsed.ast().expressions();
        let index = inputs.drop_index?;
        let drops = inputs.owned.drops();
        let ends = inputs.owned.direct_call_loan_ends();
        let points_empty = |point| {
            index.emission_rows(point, drops).is_empty()
                && index.direct_call_end_rows(point, ends).is_empty()
        };
        let continues =
            |expression| inputs.typed.expression_falls_through(self.id(expression)) == Some(true);
        let call_expr = match ast.get(body).ok()?.payload() {
            Expression::Call { .. } if inputs.return_type == int => body,
            Expression::Binary {
                left,
                operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
                right,
                ..
            } if inputs.return_type == boolean => {
                let literal = match ast.get(*right).ok()?.payload() {
                    Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed)) => {
                        *right
                    }
                    Expression::Prefix {
                        operator: PrefixOperator::Plus | PrefixOperator::Minus,
                        operand,
                        ..
                    } if matches!(
                        ast.get(*operand).ok()?.payload(),
                        Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
                    ) =>
                    {
                        *operand
                    }
                    _ => return None,
                };
                if self.expression_type(*right) != Some(int)
                    || self.expression_type(literal) != Some(int)
                    // The negative literal checker records the inner literal
                    // type, not an independent flow row. Its syntactic literal
                    // cannot exit; require the real outer expression flow.
                    || !continues(*right)
                    || !points_empty(UnitDropPoint::AfterExpression(self.id(*right)))
                    || !points_empty(UnitDropPoint::AfterExpression(self.id(literal)))
                    || !points_empty(UnitDropPoint::AfterBinaryOperands(self.id(body)))
                {
                    return None;
                }
                *left
            }
            _ => return None,
        };
        #[cfg(test)]
        stage!("whole-body-flow");
        if self.expression_type(body) != Some(inputs.return_type)
            || !continues(body)
            || !points_empty(UnitDropPoint::AfterExpression(self.id(body)))
            || !points_empty(UnitDropPoint::FunctionEntry(UnitItemId::new(
                inputs.source_unit,
                function_item,
            )))
        {
            return None;
        }
        #[cfg(test)]
        stage!("call-syntax");
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.get(call_expr).ok()?.payload()
        else {
            return None;
        };
        if !type_arguments.is_empty()
            || !matches!(ast.get(*callee).ok()?.payload(), Expression::Name)
        {
            return None;
        }
        let [a, b] = arguments.as_slice() else {
            return None;
        };
        // Two source operands must have two independent checked call-loan
        // uses. Shared permissions may refer to the same imported root.
        if self.id(a.value) == self.id(b.value) {
            return None;
        }
        let call = self.id(call_expr);
        #[cfg(test)]
        stage!("typed-call");
        let desc = inputs.typed.call(call)?;
        #[cfg(test)]
        stage!("typed-call actual {desc:?}");
        let UnitCallTarget::Declaration(target) = desc.target() else {
            return None;
        };
        let [p, q] = desc.arguments() else {
            return None;
        };
        if desc.expression() != call
            || desc.receiver().is_some()
            || desc.aborts()
            || desc.prints_line()
            || desc.text_primitive().is_some()
            || !desc.instance().type_arguments().is_empty()
            || desc.return_type() != int
            || desc.result_source() != CallableResultSource::Owned
            || !continues(call_expr)
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || self.expression_type(call_expr) != Some(int)
            || !points_empty(UnitDropPoint::AfterExpression(call))
            || !points_empty(UnitDropPoint::CallReturn(call))
        {
            return None;
        }
        #[cfg(test)]
        stage!("source-dispatch");
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let dispatch = site.dispatch_key()?;
        #[cfg(test)]
        stage!("source-dispatch actual {dispatch:?}");
        if dispatch.target() != UnitCallableTarget::Declaration(target)
            || dispatch.static_self().is_some()
            || dispatch.deinit_owner().is_some()
            || !dispatch.type_arguments().is_empty()
            || !dispatch.callable_arguments().is_empty()
            || !site.delegation().is_empty()
            || {
                let registered = inputs.function_ids.contains_key(dispatch);
                #[cfg(test)]
                stage!("source-dispatch registered={registered}");
                !registered
            }
        {
            return None;
        }
        #[cfg(test)]
        stage!("target-signature");
        let target_sig = inputs.typed.signatures().declaration(target)?.callable()?;
        #[cfg(test)]
        stage!("target-signature actual {target_sig:?}");
        if !target_sig.has_body()
            || target_sig.receiver().is_some()
            || target_sig.extension_receiver_symbol().is_some()
            || !target_sig.type_parameters().is_empty()
            || target_sig.return_type() != int
            || target_sig.result_source() != CallableResultSource::Owned
            || !matches!(target_sig.parameters(), [first, second]
                if first.ty() == string && first.mode() == ParameterMode::Borrow
                    && second.ty() == string && second.mode() == ParameterMode::Borrow)
        {
            return None;
        }
        #[cfg(test)]
        stage!("argument-loans");
        for (slot, (argument, parameter)) in [(a, p), (b, q)].into_iter().enumerate() {
            let operand = self.id(argument.value);
            #[cfg(test)]
            stage!("argument-reference slot={slot}");
            let root = self.reference(argument.value)?;
            #[cfg(test)]
            stage!("argument-facts slot={slot} root={root:?}");
            if argument.mode_marker.is_some()
                || argument.named_prefix.is_some()
                || !matches!(
                    ast.get(argument.value).ok()?.payload(),
                    Expression::Name | Expression::This
                )
                || (matches!(ast.get(argument.value).ok()?.payload(), Expression::This)
                    && receiver != Some(root))
                || ![*first, *second].contains(&root)
                || !self.borrowed_move_only_name(argument.value, string)
                || parameter.argument_index() != slot
                || parameter.parameter_index() != slot
                || parameter.mode() != ParameterMode::Borrow
                || parameter.parameter_type() != string
                || parameter.category() != ExpressionCategory::Place
                || parameter.crosses_thread()
                || inputs.typed.expression_category(operand) != Some(ExpressionCategory::Place)
                || !inputs.owned.call_argument_completed(operand)
                || !continues(argument.value)
                || !points_empty(UnitDropPoint::AfterExpression(operand))
            {
                return None;
            }
            #[cfg(test)]
            stage!("argument-loan slot={slot}");
            let loan = index.exact_call_loan(call, operand, inputs.owned.loans())?;
            #[cfg(test)]
            stage!(
                "argument-loan-facts slot={slot} kind={:?} target={:?}",
                loan.kind(),
                loan.target()
            );
            if loan.kind() != LoanKind::Shared
                || !matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == root && place.is_root())
            {
                return None;
            }
        }
        #[cfg(test)]
        stage!("final-loan-count");
        ({
            let count = index.call_loan_count(call, inputs.owned.loans());
            #[cfg(test)]
            stage!("final call-loan-count={count}");
            count == 2
        } && {
            let count = index.direct_call_end_count(call, ends);
            #[cfg(test)]
            stage!("final direct-call-end-count={count}");
            count == 0
        })
        .then_some(())
    }
}

#[cfg(test)]
mod source_identity_tests {
    use super::*;
    use lang_frontend::{
        lexer::lex,
        parser::{FunctionBody, FunctionForm, NameMarker, parse_file},
        source::SourceMap,
    };

    #[test]
    fn original_modified_root_binds_only_its_own_source_function_and_expression() {
        let text = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../lang-std/koven/text/text.ko"
        ));
        let mut sources = SourceMap::new();
        let id = sources.add_source("koven/text/text.ko", text).unwrap();
        let other_id = sources.add_source("other/text.ko", text).unwrap();
        let parsed = parse_file(&sources, &lex(&sources, id).unwrap()).unwrap();
        let other = parse_file(&sources, &lex(&sources, other_id).unwrap()).unwrap();

        let identity = |(start, end)| {
            let [root] = parsed
                .roots()
                .iter()
                .copied()
                .filter(|root| {
                    let span = parsed.ast().items().get(*root).unwrap().span();
                    (span.start(), span.end()) == (start, end)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact standard source root");
            };
            assert!(matches!(
                parsed.ast().items().get(root).unwrap().payload(),
                Item::Modified { .. }
            ));
            let (item, syntax, _) = crate::ssa::unit_lower::unwrap_modified(&parsed, root).unwrap();
            let Item::Function {
                name: NameMarker::Present(name),
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Expression { expression, .. },
                        ..
                    },
                ..
            } = syntax
            else {
                panic!("authored expression-bodied extension");
            };
            assert_ne!(root, item);
            (root, item, name, expression)
        };
        let [
            (a_root, a_item, a_name, a_body),
            (b_root, b_item, b_name, b_body),
        ] = [(3108, 3187), (3189, 3274)].map(identity);

        for (root, item, name, body) in [
            (a_root, a_item, a_name, a_body),
            (b_root, b_item, b_name, b_body),
        ] {
            assert_eq!(name.source_id(), id);
            assert_eq!(
                source_function_item(&parsed, root, name, item, &RefineBody::Expression(body)),
                Some(true)
            );
            // Identical AST indices/text in a different source cannot satisfy
            // an original declaration's source-qualified name span.
            assert_eq!(
                source_function_item(&other, root, name, item, &RefineBody::Expression(body)),
                None
            );
        }

        // A sibling modifier root, swapped child, name or body cannot
        // authenticate the selected declaration, even in the same source.
        assert_eq!(
            source_function_item(
                &parsed,
                b_root,
                a_name,
                a_item,
                &RefineBody::Expression(a_body)
            ),
            None
        );
        assert_eq!(
            source_function_item(
                &parsed,
                a_root,
                a_name,
                b_item,
                &RefineBody::Expression(a_body)
            ),
            None
        );
        assert_eq!(
            source_function_item(
                &parsed,
                a_root,
                b_name,
                a_item,
                &RefineBody::Expression(a_body)
            ),
            None
        );
        assert_eq!(
            source_function_item(
                &parsed,
                a_root,
                a_name,
                a_item,
                &RefineBody::Expression(b_body)
            ),
            None
        );
    }
}
