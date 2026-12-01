//! Source-qualified proof for an inline borrow delivered through a Range.
use super::RefineInputs;
use lang_frontend::{
    ownership_checking::{UnitDropPoint, UnitLoanTarget},
    type_checking::UnitExpressionId,
};

#[derive(Clone, Copy)]
pub(super) struct InlineCarrierReturn {
    pub(super) entry: lang_frontend::name_resolution::UnitSymbolId,
    pub(super) upstream: lang_frontend::ownership_checking::BorrowSourceLoan<UnitExpressionId>,
}

impl RefineInputs<'_> {
    /// Only a completed FE receipt can grant the two-level inherited return;
    /// ordinary short lifetimes and the carrier contract alone grant nothing.
    pub(super) fn inline_carrier_return(
        &self,
        carrier: UnitExpressionId,
    ) -> Option<InlineCarrierReturn> {
        use lang_frontend::ownership_checking::OwnershipBindingKind;
        use lang_frontend::type_checking::{
            BorrowReturnOrigin, CallableResultSource, ParameterMode,
        };
        if self.carrier_return != Some(0) || carrier.source_unit() != self.source_unit {
            return None;
        }
        let [entry] = self.parameters.as_slice() else {
            return None;
        };
        if self.modes.as_slice() != [ParameterMode::Borrow]
            || self.owned.binding_kind(*entry) != Some(OwnershipBindingKind::Shared)
        {
            return None;
        }
        let mut receipts = self
            .owned
            .borrow_results()
            .range_return_origins()
            .iter()
            .filter(|fact| fact.expression() == carrier);
        let fact = receipts.next()?;
        let [outer, upstream] = fact.inline_source()?;
        let call = self.typed.call(carrier)?;
        let list = self.typed.call(upstream.call())?;
        (receipts.next().is_none()
            && matches!(fact.origin(), UnitLoanTarget::Place(place)
                if place.is_root() && place.root() == *entry)
            && outer.call() == carrier
            && outer.argument() == upstream.call()
            && upstream.call() != carrier
            && upstream.call().source_unit() == self.source_unit
            && upstream.argument().source_unit() == self.source_unit
            && call.range_construction().is_none()
            && matches!(call.result_source(),
                CallableResultSource::Carrier(contract) if contract.origin() == BorrowReturnOrigin::Parameter(0))
            && list.borrow_return()?.origin() == BorrowReturnOrigin::Parameter(0))
            .then_some(InlineCarrierReturn { entry: *entry, upstream })
    }

    pub(super) fn inline_range_source(
        &self,
        carrier: UnitExpressionId,
        argument: UnitExpressionId,
        iteration: Option<&lang_frontend::ownership_checking::UnitIterationOwnershipPlan>,
    ) -> Option<lang_frontend::ownership_checking::BorrowSourceLoan<UnitExpressionId>> {
        use lang_frontend::ownership_checking::RangeUseSite;
        if !matches!(
            self.typed.call(carrier)?.result_source(),
            lang_frontend::type_checking::CallableResultSource::Carrier(_)
        ) {
            return None;
        }
        let binding = self.inline_range_binding(carrier);
        if let Some(binding) = binding
            && let Some(upstream) = binding.upstream_range_source()
        {
            let source = binding.source_loan()?;
            return (binding.storage()
                == lang_frontend::ownership_checking::BorrowBindingStorage::NewRangeDescriptor
                && carrier.source_unit() == self.source_unit
                && binding.binding().source_unit() == carrier.source_unit()
                && source.call() == carrier
                && source.argument() == argument
                && upstream.call() == argument
                && upstream.argument().source_unit() == self.source_unit
                && matches!(binding.origin(), UnitLoanTarget::Place(place) if place.is_root()))
            .then_some(upstream);
        }
        let fact = self.unique_inline_range_use(carrier)?;
        let origin = fact.source_loan();
        let upstream = fact.upstream_source_loan()?;
        if carrier.source_unit() != self.source_unit {
            return None;
        }
        let accepts_site = match fact.site() {
            RangeUseSite::Call(consumer)
                if iteration.is_none()
                    && consumer.source_unit() == self.source_unit
                    && consumer != carrier =>
            {
                let node = self
                    .parsed
                    .ast()
                    .expressions()
                    .get(consumer.expression())
                    .ok()?;
                if let lang_frontend::parser::Expression::Call { arguments, .. } = node.payload() {
                    let conditional = self.accepts_continuing_inline_source(
                        consumer,
                        carrier,
                        argument,
                        upstream.argument(),
                        arguments,
                    );
                    conditional
                        || self.accepts_range_first_inline_source(
                            consumer,
                            carrier,
                            argument,
                            upstream.argument(),
                        )
                        || self.accepts_paired_range_retirement(consumer, carrier, arguments)
                        || matches!(arguments.as_slice(), [arg] if arg.value == carrier.expression())
                        || self.is_inline_derived_range_consumer(
                            consumer,
                            carrier,
                            arguments,
                            fact.origin(),
                        )
                        || self.is_inline_range_pair_consumer(
                            consumer,
                            carrier,
                            arguments,
                            fact.origin(),
                        )
                } else {
                    false
                }
            }
            RangeUseSite::Iteration => {
                use lang_frontend::type_checking::IterationProvider;
                let plan = iteration?;
                let descriptor = plan.descriptor();
                let statement = descriptor.statement();
                statement.source_unit() == self.source_unit
                    && descriptor.source() == carrier
                    && descriptor.provider() == IterationProvider::RangeView
                    && self.typed.sequential_iteration(statement) == Some(descriptor)
                    && plan.source() == Some(fact.origin())
                    && self.inline_range_iteration_exits(plan)
            }
            _ => false,
        };
        (accepts_site
            && origin.call() == carrier
            && origin.argument() == argument
            && upstream.call() == argument
            && upstream.argument().source_unit() == carrier.source_unit()
            && matches!(fact.origin(), UnitLoanTarget::Place(place) if place.is_root()))
        .then_some(upstream)
    }
    pub(super) fn unique_inline_range_use(
        &self,
        carrier: UnitExpressionId,
    ) -> Option<&super::drop_index::RangeContinuation> {
        let facts = self.owned.borrow_results().range_uses();
        if let Some(index) = self.drop_index {
            index.inline_range(facts, carrier)
        } else {
            let mut uses = facts.iter().filter(|fact| {
                fact.expression() == carrier && fact.upstream_source_loan().is_some()
            });
            let first = uses.next()?;
            if uses.next().is_some() {
                return None;
            }
            Some(first)
        }
    }

    fn is_inline_range_pair_consumer(
        &self,
        consumer: UnitExpressionId,
        carrier: UnitExpressionId,
        arguments: &[lang_frontend::parser::CallArgument],
        origin: &UnitLoanTarget,
    ) -> bool {
        use lang_frontend::{
            ownership_checking::RangeUseSite,
            type_checking::{BuiltinType, CallableResultSource, UnitCallTarget, UnitTypeKind},
        };
        let [first, second] = arguments else {
            return false;
        };
        let other = match (
            first.value == carrier.expression(),
            second.value == carrier.expression(),
        ) {
            (true, false) => second.value,
            (false, true) => first.value,
            _ => return false,
        };
        let Some(call) = self.typed.call(consumer) else {
            return false;
        };
        let UnitLoanTarget::Place(root) = origin else {
            return false;
        };
        let other = UnitExpressionId::new(consumer.source_unit(), other);
        let Some(peer) = self.unique_inline_range_use(other) else {
            return false;
        };
        let UnitLoanTarget::Place(other_root) = peer.origin() else {
            return false;
        };
        let peer_source = peer.source_loan();
        let separate = root.root() != other_root.root()
            || self
                .unique_inline_range_use(carrier)
                .and_then(|current| current.upstream_source_loan())
                .zip(peer.upstream_source_loan())
                .is_some_and(|(left, right)| {
                    left.call() != right.call()
                        && left.argument() != right.argument()
                        && left.call().source_unit() == consumer.source_unit()
                        && right.call().source_unit() == consumer.source_unit()
                });
        root.is_root()
            && other_root.is_root()
            && separate
            && peer.site() == RangeUseSite::Call(consumer)
            && peer_source.call() == other
            && peer.upstream_source_loan().is_some_and(|loan| {
                loan.call() == peer_source.argument()
                    && loan.argument().source_unit() == consumer.source_unit()
            })
            && arguments
                .iter()
                .all(|arg| arg.named_prefix.is_none() && arg.mode_marker.is_none())
            && matches!(call.target(), UnitCallTarget::Declaration(_))
            && call.receiver().is_none()
            && !call.aborts()
            && call.result_source() == CallableResultSource::Owned
            && self.typed.types().get(call.return_type())
                == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            && call.arguments().len() == arguments.len()
            && self.exact_inline_range_parameter_prefix(call.arguments(), arguments)
    }

    /// Match the real positional Borrow View operands, independent of the
    /// caller's separate terminal/arity proof. The supplied AST slice is a prefix.
    pub(super) fn exact_inline_range_parameter_prefix(
        &self,
        mappings: &[lang_frontend::type_checking::UnitCallArgumentDescriptor],
        prefix: &[lang_frontend::parser::CallArgument],
    ) -> bool {
        use lang_frontend::type_checking::{IntrinsicTypeConstructor, ParameterMode, UnitTypeKind};
        prefix.iter().enumerate().all(|(index, arg)| {
            mappings.iter().any(|mapping| {
                mapping.argument_index() == index
                    && mapping.parameter_index() == index
                    && mapping.mode() == ParameterMode::Borrow
                    && !mapping.crosses_thread()
                    && self
                        .typed
                        .expression_type(UnitExpressionId::new(self.source_unit, arg.value))
                        == Some(mapping.parameter_type())
                    && matches!(
                        self.typed.types().get(mapping.parameter_type()),
                        Some(UnitTypeKind::Intrinsic {
                            constructor: IntrinsicTypeConstructor::View,
                            ..
                        })
                    )
            })
        })
    }

    fn inline_range_binding(
        &self,
        initializer: UnitExpressionId,
    ) -> Option<&super::drop_index::BindingFact> {
        let bindings = self.owned.borrow_results().bindings();
        if let Some(index) = self.drop_index {
            index.binding_initializer(bindings, initializer, None)
        } else {
            bindings
                .iter()
                .find(|binding| binding.initializer() == initializer)
        }
    }

    fn is_inline_derived_range_consumer(
        &self,
        consumer: UnitExpressionId,
        parent: UnitExpressionId,
        arguments: &[lang_frontend::parser::CallArgument],
        origin: &UnitLoanTarget,
    ) -> bool {
        use lang_frontend::type_checking::{
            BorrowReturnOrigin, BuiltinType, CallableResultSource, IntrinsicTypeConstructor,
            ParameterMode, UnitCallTarget, UnitTypeKind,
        };
        let [source, _] = arguments else {
            return false;
        };
        let Some(call) = self.typed.call(consumer) else {
            return false;
        };
        source.value == parent.expression()
            && arguments
                .iter()
                .all(|arg| arg.mode_marker.is_none() && arg.named_prefix.is_none())
            && !call.aborts()
            && call.receiver().is_none()
            && call.range_construction().is_none()
            && matches!(call.target(), UnitCallTarget::Declaration(_))
            && matches!(call.result_source(), CallableResultSource::Carrier(carrier)
                if carrier.origin() == BorrowReturnOrigin::Parameter(0))
            && matches!(call.arguments(), [first, second]
                if first.argument_index() == 0 && first.parameter_index() == 0
                && first.mode() == ParameterMode::Borrow && !first.crosses_thread()
                && matches!(self.typed.types().get(first.parameter_type()), Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::View, ..
                }))
                && self.typed.expression_type(parent) == Some(first.parameter_type())
                && second.argument_index() == 1 && second.parameter_index() == 1
                && second.mode() == ParameterMode::Borrow && !second.crosses_thread()
                && self.typed.types().get(second.parameter_type()) == Some(&UnitTypeKind::Builtin(BuiltinType::Int)))
            && (self.has_range_use(consumer, super::drop_index::RangeRole::ImmediateSource)
                || self.inline_range_binding(consumer).is_some_and(|binding| {
                    binding.binding().source_unit() == self.source_unit
                        && binding.storage() == lang_frontend::ownership_checking::BorrowBindingStorage::NewRangeDescriptor
                        && binding.upstream_range_source().is_none()
                        && binding.origin() == origin
                        && binding.source_loan().is_some_and(|loan| loan.call() == consumer && loan.argument() == parent)
                }))
    }

    fn inline_range_int_entry_operand(&self, value: lang_frontend::ast::ExpressionId) -> bool {
        use lang_frontend::{
            ownership_checking::OwnershipBindingKind, parser::Expression,
            type_checking::ParameterMode,
        };
        let Ok(node) = self.parsed.ast().expressions().get(value) else {
            return false;
        };
        if !matches!(node.payload(), Expression::Name) {
            return false;
        }
        let span = node.span();
        let Some(symbol) = self.references.get(&(span.start(), span.end())).copied() else {
            return false;
        };
        self.parameters
            .iter()
            .zip(&self.modes)
            .any(|(&parameter, &mode)| {
                parameter == symbol
                    && mode == ParameterMode::Borrow
                    && self.owned.binding_kind(symbol) == Some(OwnershipBindingKind::Shared)
            })
    }

    fn inline_range_int_element_operand(
        &self,
        plan: &lang_frontend::ownership_checking::UnitIterationOwnershipPlan,
        value: UnitExpressionId,
    ) -> bool {
        use lang_frontend::type_checking::{
            BuiltinType, Copyability, ParameterMode, UnitSequentialIterationBinding, UnitTypeKind,
        };
        let descriptor = plan.descriptor();
        let UnitSequentialIterationBinding::Name(symbol) = descriptor.binding() else {
            return false;
        };
        let [item] = plan.bindings() else {
            return false;
        };
        let Ok(node) = self.parsed.ast().expressions().get(value.expression()) else {
            return false;
        };
        let span = node.span();
        value.source_unit() == self.source_unit
            && value.source_unit() == descriptor.statement().source_unit()
            && item.symbol() == *symbol
            && descriptor.delivery() == ParameterMode::Borrow
            && self.typed.expression_type(value) == Some(descriptor.element_type())
            && self.typed.types().get(descriptor.element_type())
                == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            && self.typed.copyability(descriptor.element_type()) == Copyability::Copyable
            && matches!(node.payload(), lang_frontend::parser::Expression::Name)
            && self.references.get(&(span.start(), span.end())) == Some(symbol)
    }

    fn inline_range_iteration_exits(
        &self,
        plan: &lang_frontend::ownership_checking::UnitIterationOwnershipPlan,
    ) -> bool {
        use lang_frontend::{
            ownership_checking::{
                UnitDropTarget, UnitIterationCleanupAction as Action, UnitIterationExitKind as Exit,
            },
            parser::{Expression, Statement},
        };
        let statement = plan.descriptor().statement();
        let ast = self.parsed.ast();
        let Some(expected) = (|| {
            let Statement::For { body, .. } =
                ast.statements().get(statement.statement()).ok()?.payload()
            else {
                return None;
            };
            let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
                return None;
            };
            let stop = match elements.as_slice() {
                [_] => None,
                [first, second] => {
                    let expression =
                        |statement| match ast.statements().get(statement).ok()?.payload() {
                            Statement::Expression { expression } => Some(*expression),
                            _ => None,
                        };
                    let tail = expression(*second)?;
                    let (choice, prefix_jump) = match ast.expressions().get(tail).ok()?.payload() {
                        Expression::If { .. } => (tail, false),
                        Expression::Call { .. } => (expression(*first)?, true),
                        _ => return None,
                    };
                    let Expression::If {
                        then_branch,
                        else_branch,
                        ..
                    } = ast.expressions().get(choice).ok()?.payload()
                    else {
                        return None;
                    };
                    let jump_arm = if let Some(other) = else_branch {
                        if prefix_jump
                            || !matches!(ast.statements().get(*then_branch).ok()?.payload(),
                            Statement::ControlBody { elements } if elements.is_empty())
                        {
                            return None;
                        }
                        *other
                    } else {
                        *then_branch
                    };
                    let Statement::ControlBody { elements } =
                        ast.statements().get(jump_arm).ok()?.payload()
                    else {
                        return None;
                    };
                    let [jump] = elements.as_slice() else {
                        return None;
                    };
                    let Statement::Expression { expression } =
                        ast.statements().get(*jump).ok()?.payload()
                    else {
                        return None;
                    };
                    let jump = UnitExpressionId::new(statement.source_unit(), *expression);
                    let payload = ast.expressions().get(*expression).ok()?.payload();
                    if prefix_jump
                        && !matches!(
                            payload,
                            Expression::Continue { .. } | Expression::Return { value: None, .. }
                        )
                    {
                        return None;
                    }
                    let kind = match payload {
                        Expression::Break { .. } => Exit::Break(jump),
                        Expression::Continue { .. } => Exit::Continue(jump),
                        Expression::Return { value: None, .. } => Exit::Return(jump),
                        Expression::Return {
                            value: Some(value), ..
                        } if (ast.expressions().get(*value).ok().is_some_and(|node| {
                            let Expression::Literal(lang_frontend::parser::LiteralKind::Integer(
                                kind @ lang_frontend::parser::IntegerLiteralKind::Unsuffixed,
                            )) = node.payload()
                            else {
                                return false;
                            };
                            self.sources
                                .slice(node.span())
                                .ok()
                                .and_then(|text| {
                                    lang_frontend::type_checking::integer_literal_magnitude(
                                        text, *kind,
                                    )
                                })
                                .is_some()
                        }) || self.inline_range_int_entry_operand(*value)
                            || self.inline_range_int_element_operand(
                                plan,
                                UnitExpressionId::new(statement.source_unit(), *value),
                            ))
                            && self
                                .typed
                                .expression_type(UnitExpressionId::new(
                                    statement.source_unit(),
                                    *value,
                                ))
                                .and_then(|ty| self.typed.types().get(ty))
                                == Some(&lang_frontend::type_checking::UnitTypeKind::Builtin(
                                    lang_frontend::type_checking::BuiltinType::Int,
                                )) =>
                        {
                            Exit::Return(jump)
                        }
                        _ => return None,
                    };
                    Some((jump, kind))
                }
                _ => return None,
            };
            Some((
                lang_frontend::type_checking::UnitStatementId::new(statement.source_unit(), *body),
                stop,
            ))
        })() else {
            return false;
        };
        let (body, stop) = expected;
        let exits = plan.exits();
        let ordered_source_end = |actions: &[Action], after: Option<Action>| {
            let Some(source) = actions
                .iter()
                .position(|action| *action == Action::EndSource(statement))
            else {
                return false;
            };
            actions[..source].contains(&Action::FinishProvider(statement))
                && after.is_none_or(|action| actions[..source].contains(&action))
        };
        exits.len() == 2 + usize::from(stop.is_some())
            && exits
                .iter()
                .filter(|exit| {
                    exit.kind() == Exit::Fallthrough
                        && exit.point() == UnitDropPoint::AfterStatement(body)
                        && exit.actions().contains(&Action::EndElement(statement))
                        && !exit.actions().contains(&Action::EndSource(statement))
                })
                .count()
                == 1
            && exits
                .iter()
                .filter(|exit| {
                    exit.kind() == Exit::Exhaustion
                        && exit.point() == UnitDropPoint::LoopExit(statement)
                        && !exit.actions().contains(&Action::EndElement(statement))
                        && ordered_source_end(exit.actions(), None)
                })
                .count()
                == 1
            && stop.is_none_or(|(jump, kind)| {
                exits
                    .iter()
                    .filter(|exit| {
                        exit.kind() == kind
                            && exit.point() == UnitDropPoint::ControlTransfer(jump)
                            && match kind {
                                Exit::Break(_) => ordered_source_end(
                                    exit.actions(),
                                    Some(Action::EndElement(statement)),
                                ),
                                Exit::Continue(_) => {
                                    // The next iteration still uses the same provider and
                                    // upstream borrow. Allow exactly this item's two ends.
                                    matches!(
                                        (plan.bindings(), exit.actions()),
                                        ([item], [
                                            Action::EndBinding { statement: binding, symbol },
                                            Action::EndElement(element),
                                        ]) if *binding == statement && *element == statement
                                            && *symbol == item.symbol()
                                    )
                                }
                                Exit::Return(_) => {
                                    matches!(
                                        (plan.bindings(), exit.actions(), plan.source()),
                                        ([item], [
                                            Action::EndBinding { statement: binding, symbol },
                                            Action::EndElement(element),
                                            Action::FinishProvider(provider),
                                            Action::EndSource(source),
                                            Action::Drop(drop),
                                        ], Some(UnitLoanTarget::Place(place)))
                                            if *binding == statement && *symbol == item.symbol()
                                            && *element == statement && *provider == statement && *source == statement
                                            && place.is_root() && drop.target() == UnitDropTarget::Named(place.root())
                                            && drop.point() == exit.point() && !drop.is_conditional_temporary()
                                    )
                                }
                                _ => false,
                            }
                    })
                    .count()
                    == 1
            })
    }
}

impl RefineInputs<'_> {
    /// Shared preflight/Builder intake for the binding-keyed, exact three-link
    /// authority. Never recover a link from generic synchronous call facts.
    pub(super) fn nested_range_sources(
        &self,
        binding: &super::drop_index::BindingFact,
    ) -> Option<[lang_frontend::ownership_checking::BorrowSourceLoan<UnitExpressionId>; 3]> {
        use lang_frontend::{
            ownership_checking::BorrowBindingStorage,
            parser::Expression,
            type_checking::{
                BorrowReturnOrigin, CallableResultSource, ParameterMode, UnitCallTarget,
            },
        };

        let symbol = binding.binding();
        let receipt = self.owned.nested_range_binding(symbol)?;
        let [carrier, second, first] = receipt.source_chain();
        let root = receipt.root();
        let consumed = receipt.consumed_operand();
        let ast = self.parsed.ast().expressions();
        let root_reference = |id: UnitExpressionId| {
            if id.source_unit() != self.source_unit {
                return None;
            }
            let expression = ast.get(id.expression()).ok()?;
            let span = expression.span();
            matches!(expression.payload(), Expression::Name)
                .then(|| self.references.get(&(span.start(), span.end())).copied())
                .flatten()
        };
        // The ownership receipt names the source-qualified provider, not the
        // authored Group retained by the binding. Do not cross other AST nodes.
        let mut initializer = binding.initializer().expression();
        while let Expression::Group { expression } = ast.get(initializer).ok()?.payload() {
            initializer = *expression;
        }
        if binding.storage() != BorrowBindingStorage::NewRangeDescriptor
            || symbol.source_unit() != self.source_unit
            || root.source_unit() != self.source_unit
            || !matches!(binding.origin(), UnitLoanTarget::Place(place)
                if place.is_root() && place.root() == root)
            || binding.initializer().source_unit() != self.source_unit
            || UnitExpressionId::new(self.source_unit, initializer) != carrier.call()
            || binding.source_loan() != Some(carrier)
            || carrier.argument() != second.call()
            || second.argument() != first.call()
            || consumed.source_unit() != self.source_unit
            || root_reference(first.argument()) != Some(root)
            || root_reference(consumed) != Some(root)
        {
            return None;
        }
        for (index, source) in [carrier, second, first].into_iter().enumerate() {
            let id = source.call();
            if id.source_unit() != self.source_unit
                || source.argument().source_unit() != self.source_unit
                || id == source.argument()
            {
                return None;
            }
            let Expression::Call { arguments, .. } = ast.get(id.expression()).ok()?.payload()
            else {
                return None;
            };
            let call = self.typed.call(id)?;
            let source_formal = call
                .arguments()
                .iter()
                .find(|arg| arg.parameter_index() == 0)?;
            let selected = arguments.get(source_formal.argument_index())?;
            if source_formal.mode() != ParameterMode::Borrow
                || source_formal.argument_index() != 0
                || selected.value != source.argument().expression()
                || call.receiver().is_some()
            {
                return None;
            }
            if index == 0 {
                if !matches!(call.result_source(), CallableResultSource::Carrier(contract)
                    if contract.origin() == BorrowReturnOrigin::Parameter(0))
                {
                    return None;
                }
            } else if arguments.len() != 1
                || call.arguments().len() != 1
                || !matches!(call.target(), UnitCallTarget::Declaration(_))
                || call.borrow_return()?.origin() != BorrowReturnOrigin::Parameter(0)
                || !self
                    .source_plan
                    .call_site(self.source_token, id)
                    .is_some_and(|site| self.function_ids.contains_key(site.key()))
            {
                return None;
            }
        }
        Some([carrier, second, first])
    }
}
