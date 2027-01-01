//! RCB07: exact single ordinary suffix, not a general forwarding permission.
use super::*;
use lang_frontend::{
    name_resolution::{ScopeKind, SymbolKind},
    ownership_checking::{
        OwnershipBindingKind, UnitCallArgumentOwnershipContract, UnitCallArgumentOwnershipKind,
        UnitDropPoint, UnitLoanFact, UnitLoanTarget,
    },
    parser::{FunctionBody, FunctionForm, Item},
    type_checking::{CallableResultSource, Copyability, ExpressionCategory},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NonLastBorrowSuffix {
    pub(in crate::ssa) operand: UnitExpressionId,
    pub(in crate::ssa) root: UnitSymbolId,
    pub(in crate::ssa) ty: UnitTypeId,
    pub(in crate::ssa) result_ty: UnitTypeId,
    pub(in crate::ssa) contract: UnitCallArgumentOwnershipContract,
    pub(in crate::ssa) loan: UnitLoanFact,
    pub(in crate::ssa) callback_contract: UnitCallArgumentOwnershipContract,
    pub(in crate::ssa) callback_loan: UnitLoanFact,
}

#[derive(Default)]
pub(super) struct NonLastRows {
    contracts: BTreeMap<UnitExpressionId, Vec<usize>>,
    loans: BTreeMap<UnitExpressionId, Vec<usize>>,
    // No outgoing owner cleanup, borrowed binding or published end is
    // substituted for either incoming Shared root.
    forbidden: BTreeSet<UnitExpressionId>,
}

impl NonLastRows {
    fn index(owned: &dyn UnitLoweringFacts) -> Self {
        let mut rows = Self::default();
        for (index, fact) in owned.call_argument_contracts().iter().enumerate() {
            rows.contracts.entry(fact.call()).or_default().push(index);
        }
        for (index, fact) in owned.loans().iter().enumerate() {
            rows.loans.entry(fact.call()).or_default().push(index);
        }
        for fact in owned.value_deliveries() {
            rows.forbidden.insert(fact.call());
        }
        for fact in owned.direct_call_loan_ends() {
            rows.forbidden.insert(fact.loan().call());
        }
        for fact in owned.drops() {
            if let UnitDropPoint::CallReturn(call) = fact.point() {
                rows.forbidden.insert(call);
            }
        }
        for fact in owned.conditional_receiver_drops() {
            if let UnitDropPoint::CallReturn(call) = fact.point() {
                rows.forbidden.insert(call);
            }
        }
        for fact in owned.borrow_results().ends() {
            if let UnitDropPoint::CallReturn(call) = fact.point() {
                rows.forbidden.insert(call);
            }
        }
        rows
    }

    fn exact_argument(
        &self,
        owned: &dyn UnitLoweringFacts,
        call: UnitExpressionId,
        operand: UnitExpressionId,
        root: UnitSymbolId,
    ) -> Option<(UnitCallArgumentOwnershipContract, UnitLoanFact)> {
        let contracts = self.contracts.get(&call)?;
        let loans = self.loans.get(&call)?;
        if contracts.len() != 2 || loans.len() != 2 || self.forbidden.contains(&call) {
            return None;
        }
        let [contract] = contracts
            .iter()
            .filter_map(|&index| owned.call_argument_contracts().get(index))
            .filter(|row| row.argument() == operand)
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        let [loan] = loans
            .iter()
            .filter_map(|&index| owned.loans().get(index))
            .filter(|row| row.argument() == operand)
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        (contract.call() == call
            && contract.kind() == UnitCallArgumentOwnershipKind::SharedLoan
            && contract.category() == ExpressionCategory::Place
            && !contract.crosses_thread()
            && loan.call() == call
            && loan.kind() == LoanKind::Shared
            && matches!(loan.target(), UnitLoanTarget::Place(place)
                if place.is_root() && place.root() == root)
            && loan.begin_span() == contract.loan_begin_span()
            && loan.end_span() == contract.call_span()
            && loan.parameter_span() == contract.parameter_span())
        .then(|| (*contract, loan.clone()))
    }
}

impl CallablePlanner<'_> {
    /// The sole exception to last-argument forwarding: one direct Borrow
    /// List<Int> name, passed unchanged from the same ordinary source formal.
    pub(super) fn non_last_borrow_suffix(
        &self,
        outer: UnitCallableTarget,
        formal: UnitSymbolId,
        site: UnitExpressionId,
        target: UnitCallableTarget,
    ) -> Option<NonLastBorrowSuffix> {
        let outer_template = self.templates.get(*self.by_target.get(&outer)?)?;
        let target_template = self.templates.get(*self.by_target.get(&target)?)?;
        let source = site.source_unit();
        if formal.source_unit() != source
            || outer_template.source_unit != source
            || target_template.source_unit != source
            || outer_template.owner.is_some()
            || target_template.owner.is_some()
            || outer_template.deinit
            || target_template.deinit
            || !outer_template.type_parameters.is_empty()
            || !target_template.type_parameters.is_empty()
        {
            return None;
        }
        let names = self.names.names();
        let parsed = self.parsed.get(source.index())?;
        let ast = parsed.ast();
        for template in [outer_template, target_template] {
            let UnitCallableTarget::Declaration(decl) = template.target else {
                return None;
            };
            let declaration = names.index().declarations().get(decl.index())?;
            let symbol = names.declaration_symbol(decl)?;
            let resolution = names.source_units().get(source.index())?.resolution();
            let row = resolution.symbols().get(symbol.symbol().index())?;
            let scope = resolution.scopes().get(row.scope().index())?;
            if declaration.id() != decl
                || declaration.root() != template.item
                || declaration.source_unit() != source
                || declaration.kind() != SymbolKind::Function
                || symbol.source_unit() != source
                || row.id() != symbol.symbol()
                || row.kind() != SymbolKind::Function
                || row.is_synthetic()
                || row.span() != declaration.name_span()
                || scope.kind() != ScopeKind::File
                || scope.parent().is_some()
            {
                return None;
            }
        }
        let outer_sig = unit_callable_signature(self.typed, outer)?;
        let target_sig = unit_callable_signature(self.typed, target)?;
        let [xs, callback] = outer_sig.parameters() else {
            return None;
        };
        let [callee_callback, callee_xs] = target_sig.parameters() else {
            return None;
        };
        for (template, params) in [
            (outer_template, [xs, callback]),
            (target_template, [callee_callback, callee_xs]),
        ] {
            let Item::Function {
                parameters,
                extension_receiver: None,
                type_parameters,
                ..
            } = ast.items().get(template.item).ok()?.payload()
            else {
                return None;
            };
            let [first, second] = parameters.as_slice() else {
                return None;
            };
            if !type_parameters.is_empty() {
                return None;
            }
            for (declared, parameter) in [first, second].into_iter().zip(params) {
                let lang_frontend::parser::NameMarker::Present(marker) = declared.name else {
                    return None;
                };
                let symbol = parameter.symbol()?;
                let row = names
                    .source_units()
                    .get(source.index())?
                    .resolution()
                    .symbols()
                    .get(symbol.symbol().index())?;
                if symbol.source_unit() != source
                    || row.id() != symbol.symbol()
                    || row.span() != marker
                    || row.kind() != SymbolKind::ValueParameter
                    || row.is_synthetic()
                    || !matches!(
                        declared.mode_marker,
                        None | Some(lang_frontend::parser::ParameterModeMarker::Borrow(_))
                    )
                    || self.typed.symbol_type(symbol) != Some(parameter.ty())
                    || self.owned.binding_kind(symbol) != Some(OwnershipBindingKind::Shared)
                {
                    return None;
                }
            }
        }
        let root = xs.symbol()?;
        let int = self.typed.types().builtin(BuiltinType::Int)?;
        // The borrowed element and writable capture still use the original
        // Int contract. Only the independently checked scalar result varies.
        let result_ty = outer_sig.return_type();
        let signature_rejected = !matches!(
            self.typed.types().get(result_ty),
            Some(UnitTypeKind::Builtin(
                BuiltinType::Int | BuiltinType::Long | BuiltinType::Float
            ))
        ) || self.typed.copyability(result_ty) != Copyability::Copyable
            || callback.symbol() != Some(formal)
            || root == formal
            || root.source_unit() != source
            || self.owned.binding_kind(root) != Some(OwnershipBindingKind::Shared)
            || self.owned.binding_kind(formal) != Some(OwnershipBindingKind::Shared)
            || self.typed.symbol_type(root) != Some(xs.ty())
            || !matches!(self.typed.types().get(xs.ty()),
                Some(UnitTypeKind::Intrinsic {constructor: IntrinsicTypeConstructor::List,arguments})
                    if arguments.as_slice()==[int])
            || !matches!(self.typed.types().get(callback.ty()),
                Some(UnitTypeKind::Function {move_only:false,return_type,parameters})
                    if *return_type==result_ty && matches!(parameters.as_slice(), [p] if p.ty()==int && p.mode()==ParameterMode::Borrow))
            || callee_callback.ty() != callback.ty()
            || callee_xs.ty() != xs.ty()
            || [xs, callback, callee_callback, callee_xs]
                .iter()
                .any(|p| p.mode() != ParameterMode::Borrow)
            || target_sig.return_type() != result_ty
            || outer_sig.result_source() != CallableResultSource::Owned
            || target_sig.result_source() != CallableResultSource::Owned
            || outer_sig.receiver().is_some()
            || target_sig.receiver().is_some()
            || !outer_sig.type_parameters().is_empty()
            || !target_sig.type_parameters().is_empty();
        #[cfg(test)]
        self.observe_non_last_planner(site, "non-last-signature", !signature_rejected);
        if signature_rejected {
            return None;
        }
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Expression { expression, .. },
                    result_source: None,
                    ..
                },
            ..
        } = ast.items().get(outer_template.item).ok()?.payload()
        else {
            return None;
        };
        if *expression != site.expression() {
            return None;
        }
        let node = ast.expressions().get(site.expression()).ok()?;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = node.payload()
        else {
            return None;
        };
        let [first, second] = arguments.as_slice() else {
            return None;
        };
        let desc = self.typed.call(site)?;
        let [first_map, second_map] = desc.arguments() else {
            return None;
        };
        let UnitCallableTarget::Declaration(target_decl) = target else {
            return None;
        };
        let callee_node = ast.expressions().get(*callee).ok()?;
        let [reference] = names.references_at(source, callee_node.span()) else {
            return None;
        };
        if !type_arguments.is_empty()
            || !matches!(callee_node.payload(), Expression::Name)
            || reference.target() != &UnitReferenceTarget::Declaration(target_decl)
            || desc.target() != UnitCallTarget::Declaration(target_decl)
            || desc.receiver().is_some()
            || desc.borrow_return().is_some()
            || desc.aborts()
            || desc.return_type() != result_ty
            || desc.result_source() != CallableResultSource::Owned
            || !desc.instance().type_arguments().is_empty()
            || !self.owned.call_site_was_entered(site)
            || self.owned.call_may_dispatch(site) != Some(true)
            || self.typed.expression_falls_through(site) != Some(true)
        {
            return None;
        }
        let rows = self
            .scoped_borrowed_evidence
            .non_last
            .get_or_init(|| NonLastRows::index(self.owned));
        let mut checked = Vec::new();
        for (ordinal, (arg, mapping, symbol, parameter)) in [
            (first, first_map, formal, callee_callback),
            (second, second_map, root, callee_xs),
        ]
        .into_iter()
        .enumerate()
        {
            let id = UnitExpressionId::new(source, arg.value);
            let actual = ast.expressions().get(arg.value).ok()?;
            let [reference] = names.references_at(source, actual.span()) else {
                return None;
            };
            let (contract, loan) = rows.exact_argument(self.owned, site, id, symbol)?;
            if arg.named_prefix.is_some()
                || arg.mode_marker.is_some()
                || !matches!(actual.payload(), Expression::Name)
                || reference.target() != &UnitReferenceTarget::Symbol(symbol)
                || self.typed.expression_type(id) != Some(parameter.ty())
                || self.typed.expression_falls_through(id) != Some(true)
                || !self.owned.call_argument_completed(id)
                || mapping.argument_index() != ordinal
                || mapping.parameter_index() != ordinal
                || mapping.mode() != ParameterMode::Borrow
                || mapping.parameter_type() != parameter.ty()
                || mapping.category() != ExpressionCategory::Place
                || mapping.crosses_thread()
                || contract.parameter_index() != ordinal
                || contract.parameter_type() != parameter.ty()
                || contract.argument_span() != actual.span()
                || contract.call_span() != node.span()
                || contract.parameter_span() != Some(parameter.span())
                || contract.loan_begin_span() != actual.span()
            {
                return None;
            }
            checked.push((id, contract, loan));
        }
        let [
            (_, callback_contract, callback_loan),
            (operand, contract, loan),
        ]: [(
            UnitExpressionId,
            UnitCallArgumentOwnershipContract,
            UnitLoanFact,
        ); 2] = checked.try_into().ok()?;
        Some(NonLastBorrowSuffix {
            operand,
            root,
            ty: xs.ty(),
            result_ty,
            contract,
            loan,
            callback_contract,
            callback_loan,
        })
    }
}
