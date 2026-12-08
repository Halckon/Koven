//! Exact two-call return rooted in one inherited, shared String parameter.
use super::*;
use crate::type_checking::{
    BorrowReturnOrigin, BuiltinType, CallableResultSource, ParameterMode, UnitCallTarget,
    UnitTypeKind, UnitTypeRefId,
};
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(super) struct Scope {
    outer: UnitExpressionId,
    inner: UnitExpressionId,
    operand: UnitExpressionId,
    root: UnitSymbolId,
    first_loan: usize,
}

#[derive(Default)]
pub(super) struct Returns {
    active: Option<Scope>,
    expected: BTreeMap<UnitExpressionId, Option<[UnitLoanFact; 2]>>,
    calls: BTreeMap<UnitExpressionId, UnitExpressionId>,
    locals: BTreeMap<UnitExpressionId, LocalSite>,
    roots: BTreeMap<UnitSymbolId, UnitExpressionId>,
    bindings: BTreeMap<UnitSymbolId, UnitExpressionId>,
}

#[derive(Clone, Copy)]
pub(super) struct LocalSite {
    pub(super) outer: UnitExpressionId,
    pub(super) initializer: UnitExpressionId,
    pub(super) factory: Option<crate::name_resolution::DeclarationId>,
    pub(super) binding: UnitSymbolId,
    pub(super) receipt_end: crate::type_checking::UnitStatementId,
    pub(super) take: UnitExpressionId,
}

impl Returns {
    pub(super) fn pair(&self, call: UnitExpressionId) -> Option<&[UnitLoanFact; 2]> {
        self.expected.get(self.calls.get(&call)?)?.as_ref()
    }

    pub(super) fn local_root(&self, root: UnitSymbolId) -> Option<LocalSite> {
        self.locals.get(self.roots.get(&root)?).copied()
    }

    pub(super) fn is_local(&self, outer: UnitExpressionId) -> bool {
        self.locals.contains_key(&outer)
    }

    pub(super) fn local_binding(&self, binding: UnitSymbolId) -> Option<LocalSite> {
        self.locals.get(self.bindings.get(&binding)?).copied()
    }

    pub(super) fn first_unsealed(
        &self,
        sealed: &BTreeSet<UnitExpressionId>,
    ) -> Option<UnitExpressionId> {
        self.expected
            .iter()
            .find_map(|(id, proof)| (proof.is_none() || !sealed.contains(id)).then_some(*id))
    }
}

impl Checker<'_> {
    pub(super) fn veto_nested_borrow_returns(
        &mut self,
        sealed: &BTreeSet<UnitExpressionId>,
    ) -> Result<bool, OwnershipCheckingError> {
        let Some(missing) = self.nested_borrow_returns.first_unsealed(sealed) else {
            return Ok(false);
        };
        let span = self
            .parsed
            .ast()
            .expressions()
            .get(missing.expression())?
            .span();
        self.emit_borrow_binding_diagnostic(
            crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
            "nested borrow return custody is not proven",
            span,
        )?;
        Ok(true)
    }

    pub(super) fn enter_nested_borrow_return(
        &mut self,
        expression: ExpressionId,
        state: &State,
    ) -> Option<Scope> {
        let selected = self
            .nested_borrow_return_scope(expression, state)
            .filter(|s| {
                !self.nested_borrow_returns.expected.contains_key(&s.outer)
                    && !self.nested_borrow_returns.calls.contains_key(&s.inner)
            });
        if let Some(s) = selected {
            self.nested_borrow_returns.expected.insert(s.outer, None);
            self.nested_borrow_returns.calls.insert(s.outer, s.outer);
            self.nested_borrow_returns.calls.insert(s.inner, s.outer);
        }
        std::mem::replace(&mut self.nested_borrow_returns.active, selected)
    }

    pub(super) fn select_list_range_pair(
        &mut self,
        outer: ExpressionId,
        root: UnitSymbolId,
        ty: crate::type_checking::UnitTypeId,
    ) -> bool {
        let Some(scope) = self.qualified_nested_string_pair(outer, root, ty) else {
            return false;
        };
        if self.nested_borrow_returns.active.is_some()
            || self
                .nested_borrow_returns
                .expected
                .contains_key(&scope.outer)
            || self.nested_borrow_returns.calls.contains_key(&scope.outer)
            || self.nested_borrow_returns.calls.contains_key(&scope.inner)
        {
            return false;
        }
        // Only the existing evaluator's exact real two-fact capture can fill this.
        self.nested_borrow_returns
            .expected
            .insert(scope.outer, None);
        self.nested_borrow_returns
            .calls
            .insert(scope.outer, scope.outer);
        self.nested_borrow_returns
            .calls
            .insert(scope.inner, scope.outer);
        self.nested_borrow_returns.active = Some(scope);
        true
    }

    pub(super) fn restore_nested_borrow_return(&mut self, prior: Option<Scope>) {
        self.nested_borrow_returns.active = prior;
    }

    // Root item is already recorded by the same source's regular Checker walk.
    // Do not rescan the tree or guess from the returned expression spelling.
    fn nested_borrow_return_scope(&self, expression: ExpressionId, state: &State) -> Option<Scope> {
        use crate::parser::{FunctionBody, FunctionForm, Item};
        let source = self.current_borrow_return?.source();
        let root = source.symbol?;
        if self.constant_control
            || source.new_range
            || self.current_receiver.is_some()
            || self.symbol_kind(root) != Some(SymbolKind::ValueParameter)
            || self.bindings.get(&root)?.kind() != OwnershipBindingKind::Shared
            || state.moved.contains_key(&root)
            || state.borrow_bindings.contains_key(&root)
            || !state.loans.is_empty()
        {
            return None;
        }
        let item = self.active_same_backing_item?;
        let ast = self.parsed.ast();
        let Item::Function {
            extension_receiver: None,
            parameters,
            type_parameters,
            form:
                FunctionForm::Explicit {
                    body:
                        FunctionBody::Expression {
                            expression: body, ..
                        },
                    ..
                },
            ..
        } = ast.items().get(item.item()).ok()?.payload()
        else {
            return None;
        };
        let [parameter] = parameters.as_slice() else {
            return None;
        };
        if *body != expression
            || !type_parameters.is_empty()
            || self.marker_symbol(parameter.name).copied() != Some(root)
        {
            return None;
        }
        let ty = self.typed.symbol_type(root)?;
        if self.typed.types().get(ty) != Some(&UnitTypeKind::Builtin(BuiltinType::String))
            || self
                .typed
                .type_ref_type(UnitTypeRefId::new(self.source_unit, source.type_ref))
                != Some(ty)
        {
            return None;
        }
        self.qualified_nested_string_pair(expression, root, ty)
    }

    fn qualified_nested_string_pair(
        &self,
        expression: ExpressionId,
        root: UnitSymbolId,
        ty: crate::type_checking::UnitTypeId,
    ) -> Option<Scope> {
        use crate::parser::Expression;
        let ast = self.parsed.ast();
        let call = |expr| {
            let node = ast.expressions().get(expr).ok()?;
            let Expression::Call {
                callee,
                arguments,
                type_arguments,
                ..
            } = node.payload()
            else {
                return None;
            };
            let [argument] = arguments.as_slice() else {
                return None;
            };
            let descriptor = self.typed.call(self.unit_expression(expr))?;
            let [map] = descriptor.arguments() else {
                return None;
            };
            (matches!(ast.expressions().get(*callee).ok()?.payload(), Expression::Name)
                && type_arguments.is_empty() && descriptor.instance().type_arguments().is_empty()
                && argument.mode_marker.is_none() && argument.named_prefix.is_none()
                && descriptor.receiver().is_none() && !descriptor.aborts()
                && self.typed.expression_falls_through(self.unit_expression(expr)) == Some(true)
                && matches!(descriptor.target(), UnitCallTarget::Declaration(_))
                && matches!(descriptor.result_source(), CallableResultSource::Borrow(c) if c.origin() == BorrowReturnOrigin::Parameter(0))
                && descriptor.return_type() == ty && map.parameter_type() == ty
                && map.argument_index() == 0 && map.parameter_index() == 0 && map.mode() == ParameterMode::Borrow && !map.crosses_thread()).then_some(argument.value)
        };
        let inner = call(expression)?;
        let operand = call(inner)?;
        let place = self.place(operand).ok()??;
        if !matches!(
            ast.expressions().get(operand).ok()?.payload(),
            Expression::Name
        ) || !place.is_root()
            || place.root() != root
        {
            return None;
        }
        Some(Scope {
            outer: self.unit_expression(expression),
            inner: self.unit_expression(inner),
            operand: self.unit_expression(operand),
            root,
            first_loan: self.loans.len(),
        })
    }

    pub(super) fn enter_exact_nested_local_binding(
        &mut self,
        marker: Span,
        name: crate::parser::NameMarker,
        expression: ExpressionId,
        operand: Option<ExpressionId>,
        state: &State,
    ) -> Option<(Option<Scope>, UnitExpressionId)> {
        if self.current_borrow_return.is_some()
            || self.current_receiver.is_some()
            || self.constant_control
            || !state.loans.is_empty()
            || self.nested_borrow_returns.active.is_some()
        {
            return None;
        }
        let place = self.place(operand?).ok()??;
        let root = place.root();
        let binding = self.marker_symbol(name).copied()?;
        let ty = self.typed.symbol_type(root)?;
        if !place.is_root()
            || binding == root
            || self.symbol_kind(root) != Some(SymbolKind::Variable)
            || !self.is_move_only_variable(root)
            || state.moved.contains_key(&root)
            || state.non_owning.contains_key(&root)
            || state.borrow_bindings.contains_key(&root)
            || self.typed.types().get(ty) != Some(&UnitTypeKind::Builtin(BuiltinType::String))
        {
            return None;
        }
        let scope = self.qualified_nested_string_pair(expression, root, ty)?;
        let site = self.exact_nested_local_site(root, binding, marker, scope.outer, ty)?;
        if self
            .nested_borrow_returns
            .expected
            .contains_key(&scope.outer)
            || self.nested_borrow_returns.calls.contains_key(&scope.inner)
            || self.nested_borrow_returns.roots.contains_key(&root)
            || self.nested_borrow_returns.bindings.contains_key(&binding)
        {
            return None;
        }
        self.nested_borrow_returns
            .expected
            .insert(scope.outer, None);
        self.nested_borrow_returns
            .calls
            .insert(scope.outer, scope.outer);
        self.nested_borrow_returns
            .calls
            .insert(scope.inner, scope.outer);
        self.nested_borrow_returns.locals.insert(scope.outer, site);
        self.nested_borrow_returns.roots.insert(root, scope.outer);
        self.nested_borrow_returns
            .bindings
            .insert(binding, scope.outer);
        Some((
            self.nested_borrow_returns.active.replace(scope),
            scope.outer,
        ))
    }

    fn exact_nested_local_site(
        &self,
        root: UnitSymbolId,
        binding: UnitSymbolId,
        marker: Span,
        outer: UnitExpressionId,
        ty: crate::type_checking::UnitTypeId,
    ) -> Option<LocalSite> {
        use crate::parser::{
            Expression, FunctionBody, FunctionForm, Item, Statement, VariableKind,
        };
        let active = self.active_same_backing_item?;
        let ast = self.parsed.ast();
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    ..
                },
            parameters,
            type_parameters,
            extension_receiver: None,
            ..
        } = ast.items().get(active.item()).ok()?.payload()
        else {
            return None;
        };
        if !parameters.is_empty() || !type_parameters.is_empty() {
            return None;
        }
        let block = |node| match ast.statements().get(node).ok()?.payload() {
            Statement::Block { elements } => Some(elements.as_slice()),
            _ => None,
        };
        let variable = |node| match ast.statements().get(node).ok()?.payload() {
            Statement::LocalVariable { declaration } => ast.items().get(*declaration).ok(),
            _ => None,
        };
        let [first, inner, sink] = block(*body)? else {
            return None;
        };
        let [local, observer] = block(*inner)? else {
            return None;
        };
        let Item::Variable {
            name,
            kind: VariableKind::Val,
            initializer,
            ..
        } = variable(*first)?.payload()
        else {
            return None;
        };
        let Item::Variable {
            name: local_name,
            kind: VariableKind::BorrowVal(local_marker),
            initializer: actual,
            ..
        } = variable(*local)?.payload()
        else {
            return None;
        };
        if self.marker_symbol(*name).copied() != Some(root)
            || self.marker_symbol(*local_name).copied() != Some(binding)
            || *local_marker != marker
            || self.unit_expression(*actual) != outer
        {
            return None;
        }
        let initializer = self.unit_expression(*initializer);
        let factory = if self.literal_clone_birth(self.parsed, initializer, ty) {
            None
        } else {
            Some(self.exact_nullary_owned_string_factory(initializer, ty)?)
        };
        let call = |node, symbol, mode| {
            let Statement::Expression { expression } = ast.statements().get(node).ok()?.payload()
            else {
                return None;
            };
            let Expression::Call {
                callee,
                arguments,
                type_arguments,
                ..
            } = ast.expressions().get(*expression).ok()?.payload()
            else {
                return None;
            };
            let [arg] = arguments.as_slice() else {
                return None;
            };
            let call = self.typed.call(self.unit_expression(*expression))?;
            let [parameter] = call.arguments() else {
                return None;
            };
            let operand = ast.expressions().get(arg.value).ok()?;
            if !type_arguments.is_empty()
                || arg.mode_marker.is_some()
                || arg.named_prefix.is_some()
                || !matches!(operand.payload(), Expression::Name)
                || !matches!(
                    ast.expressions().get(*callee).ok()?.payload(),
                    Expression::Name
                )
                || self.reference_symbol(operand.span()) != Some(symbol)
                || parameter.mode() != mode
                || parameter.parameter_type() != ty
                || parameter.argument_index() != 0
                || parameter.parameter_index() != 0
                || parameter.crosses_thread()
                || !call.instance().type_arguments().is_empty()
                || call.receiver().is_some()
                || call.aborts()
                || call.result_source() != CallableResultSource::Owned
                || self.typed.types().get(call.return_type())
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
                || self
                    .typed
                    .expression_falls_through(self.unit_expression(*expression))
                    != Some(true)
            {
                return None;
            }
            Some((call, self.unit_expression(arg.value)))
        };
        let (read, _) = call(*observer, binding, ParameterMode::Borrow)?;
        let (take, operand) = call(*sink, root, ParameterMode::Value)?;
        if !read.prints_line()
            || !matches!(read.target(), UnitCallTarget::External(_))
            || !matches!(take.target(), UnitCallTarget::Declaration(_))
        {
            return None;
        }
        Some(LocalSite {
            outer,
            initializer,
            factory,
            binding,
            receipt_end: crate::type_checking::UnitStatementId::new(self.source_unit, *observer),
            take: operand,
        })
    }

    fn literal_clone_birth(
        &self,
        file: &crate::parser::ParsedFile,
        initializer: UnitExpressionId,
        ty: crate::type_checking::UnitTypeId,
    ) -> bool {
        use crate::parser::{Expression, StringPart};
        self.typed.string_operation(initializer).is_some_and(|clone| {
            clone.expression() == initializer
                && clone.receiver().source_unit() == initializer.source_unit()
                && clone.kind() == crate::type_checking::StringOperationKind::Clone
                && clone.result_type() == ty
                && self.typed.expression_falls_through(initializer) == Some(true)
                && matches!(file.ast().expressions().get(clone.receiver().expression()).ok().map(|n| n.payload()),
                    Some(Expression::String { parts }) if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
        })
    }

    fn exact_nullary_owned_string_factory(
        &self,
        initializer: UnitExpressionId,
        ty: crate::type_checking::UnitTypeId,
    ) -> Option<crate::name_resolution::DeclarationId> {
        use crate::parser::{Expression, FunctionBody, FunctionForm, Item};
        let ast = self.parsed.ast();
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast
            .expressions()
            .get(initializer.expression())
            .ok()?
            .payload()
        else {
            return None;
        };
        let call = self.typed.call(initializer)?;
        let UnitCallTarget::Declaration(target) = call.target() else {
            return None;
        };
        if !arguments.is_empty()
            || !type_arguments.is_empty()
            || !matches!(
                ast.expressions().get(*callee).ok()?.payload(),
                Expression::Name
            )
            || !call.arguments().is_empty()
            || !call.instance().type_arguments().is_empty()
            || call.receiver().is_some()
            || call.aborts()
            || call.return_type() != ty
            || call.result_source() != CallableResultSource::Owned
            || !self.entered_calls.contains(&initializer)
            || self.call_dispatch.get(&initializer) != Some(&true)
            || self.typed.expression_falls_through(initializer) != Some(true)
        {
            return None;
        }
        let declaration = self.names.index().declarations().get(target.index())?;
        let file = *self
            .parsed_sources?
            .get(&declaration.name_span().source_id())?;
        let Item::Function {
            parameters,
            type_parameters,
            extension_receiver: None,
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Expression { expression, .. },
                    ..
                },
            ..
        } = file.ast().items().get(declaration.root()).ok()?.payload()
        else {
            return None;
        };
        (parameters.is_empty()
            && type_parameters.is_empty()
            && self.literal_clone_birth(
                file,
                UnitExpressionId::new(declaration.source_unit(), *expression),
                ty,
            ))
        .then_some(target)
    }

    pub(super) fn is_nested_return_argument(
        &self,
        call: ExpressionId,
        inner: ExpressionId,
        source: ExpressionId,
    ) -> bool {
        self.nested_borrow_returns.active.is_some_and(|s| {
            s.outer.expression() == call
                && s.inner.expression() == inner
                && s.operand.expression() == source
        })
    }

    pub(super) fn capture_nested_return_upstream(
        &mut self,
        outer: UnitExpressionId,
        state: &State,
    ) -> Option<Span> {
        if let Some(extra) =
            super::inline_range_custody::nested_range_binding::extra_at_carrier_completion(
                self, outer, state,
            )
        {
            return Some(extra);
        }
        let s = self
            .nested_borrow_returns
            .active
            .filter(|s| s.outer == outer)?;
        let rows = self.loans.get(s.first_loan..)?;
        let [upstream, child] = rows else { return None };
        let root = |loan: &UnitLoanFact| {
            loan.kind() == LoanKind::Shared
                && matches!(loan.target(), UnitLoanTarget::Place(p) if p.is_root() && p.root() == s.root)
        };
        let synchronous = self.borrow_results.call_uses.last().is_some_and(|row| {
            row.call() == s.outer
                && row.argument() == s.inner
                && row.expression() == s.inner
                && (row.source_loan().call(), row.source_loan().argument()) == (s.inner, s.operand)
        });
        let synchronous = if super::inline_range_custody::nested_range_binding::selected_inner(
            self, s.outer, s.inner,
        ) {
            !synchronous
                && super::inline_range_custody::nested_range_binding::transport_root(
                    self, state, s.outer, s.inner,
                )
                .is_some()
        } else {
            synchronous
        };

        if !root(upstream) || !root(child) || upstream.begin_span() == child.begin_span()
            || (upstream.call(), upstream.argument()) != (s.inner, s.operand)
            || (child.call(), child.argument()) != (s.outer, s.inner)
            || !synchronous
            || state.loans.len() != 2
            || rows.iter().any(|row| !state.loans.iter().any(|live|
                live.owner == ActiveLoanOwner::Call(outer) && live.kind == LoanKind::Shared && !live.reserved
                && live.origin == row.begin_span()
                && matches!(&live.target, ActiveLoanTarget::Place(p) if p.is_root() && p.root() == s.root)))
        { return None; }
        let mark = self.nested_borrow_returns.expected.get_mut(&outer)?;
        if mark.is_some() {
            return None;
        }
        *mark = Some([upstream.clone(), child.clone()]);
        Some(upstream.begin_span())
    }
}
