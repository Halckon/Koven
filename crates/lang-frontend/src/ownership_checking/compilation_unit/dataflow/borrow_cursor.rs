//! 只读 `borrow var` 游标（Guide 10「只读游标」，SPEC-1381）：整根冻结的声明与同根换绑。
//!
//! 游标的 loan 始终覆盖整个根：根是局部或参数时为该根的整根 place，根是当前 receiver 的字段时
//! 为整个 receiver。换绑先建新 loan 再结束旧 loan，两者同根同范围，所以持有不间断，流状态不变，
//! 回边与分支合流不需要固定点。
use super::{
    AccessKind, ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, Checker, ExpressionUse, Flows,
    OwnershipCheckingError, State,
};
use crate::{
    ast::ExpressionId,
    diagnostic::{Diagnostic, Severity, codes},
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{
        BorrowBindingStorage, BorrowRebindFact, BorrowSourceLoan, UnitLoanTarget as LoanTarget,
        UnitOwnershipPlace as OwnershipPlace, borrow_result::origin_expression,
    },
    parser::{AssignmentOperator, Expression, NameMarker, VariableKind},
    source::Span,
    type_checking::{IntrinsicTypeConstructor, UnitTypeId, UnitTypeKind},
};

impl Checker<'_> {
    /// 声明沿用 `borrow val` 的来源检查，随后把 loan 放宽到整根。
    pub(super) fn check_borrow_cursor(
        &mut self,
        name: NameMarker,
        initializer: ExpressionId,
        marker: Span,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let binding = self.marker_symbol(name).copied();
        if let Some(message) = self.unsupported_cursor_source(initializer, binding, &state)? {
            self.emit_borrow_binding_diagnostic(codes::UNSUPPORTED_BORROW_FLOW, message, marker)?;
            return Ok(Flows::next(state));
        }
        let mut flows = self.check_borrow_binding(name, initializer, marker, state)?;
        let (Some(binding), Some(next)) = (binding, flows.next.as_mut()) else {
            return Ok(flows);
        };
        let Some(origin) = next.borrow_bindings.get(&binding).cloned() else {
            return Ok(flows);
        };
        let root = OwnershipPlace::new(origin.root(), Vec::new());
        // 来源投影已检查；整根还要与不相交字段上的独占 loan 核对一次。
        self.access_cursor_root(&root, marker, next)?;
        let owner = ActiveLoanOwner::BorrowBinding(binding);
        next.loans.retain(|loan| loan.owner != owner);
        next.loans.push(ActiveLoan {
            owner,
            target: self.cursor_loan_target(&root),
            kind: crate::ownership_checking::LoanKind::Shared,
            reserved: false,
            origin: marker,
        });
        next.borrow_bindings.insert(binding, root.clone());
        let facts = &mut self.borrow_results;
        facts
            .indexed_binding_traces
            .retain(|trace| trace.binding != binding);
        if let Some(fact) = facts
            .bindings
            .iter_mut()
            .rfind(|fact| fact.binding == binding)
        {
            fact.origin = LoanTarget::Place(root);
            fact.cursor = true;
        }
        Ok(flows)
    }

    /// 普通赋值目标是仍然有效的游标时返回其符号；其余赋值照旧处理。
    pub(super) fn cursor_rebind_target(
        &self,
        target: ExpressionId,
        operator: AssignmentOperator,
        state: &State,
    ) -> Result<Option<UnitSymbolId>, OwnershipCheckingError> {
        if operator != AssignmentOperator::Assign {
            return Ok(None);
        }
        Ok(self.expression_root_symbol(target)?.filter(|symbol| {
            matches!(
                self.variable_kinds.get(symbol),
                Some(VariableKind::BorrowVar(_))
            ) && state.borrow_bindings.contains_key(symbol)
        }))
    }

    /// 换绑：旧 loan 在右侧求值期间仍有效；新来源必须归一到同一个根。
    pub(super) fn check_borrow_rebind(
        &mut self,
        assignment: ExpressionId,
        binding: UnitSymbolId,
        value: ExpressionId,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let value_span = self.parsed.ast().expressions().get(value)?.span();
        if let Some(message) = self.unsupported_cursor_source(value, Some(binding), &state)? {
            self.emit_borrow_binding_diagnostic(
                codes::UNSUPPORTED_BORROW_FLOW,
                message,
                value_span,
            )?;
            return Ok(Flows::next(state));
        }
        let call = self.borrow_result_call(value);
        let actual = origin_expression(self.parsed, value, |call| self.borrowed_call_source(call))?;
        let before = self.diagnostics.len();
        let previous = std::mem::replace(&mut self.allowed_borrow_call, call);
        let checked = self.check_expression(value, state, ExpressionUse::Read);
        self.allowed_borrow_call = previous;
        let mut flows = checked?;
        let Some(next) = flows.next.as_mut() else {
            return Ok(flows);
        };
        // 游标持有的整根 loan 已覆盖来源调用的 loan，返回后不需要另行保留。
        if let Some(call) = call {
            let owner = ActiveLoanOwner::Call(self.unit_expression(call));
            next.loans.retain(|loan| loan.owner != owner);
        }
        if self.diagnostics.len() != before {
            return Ok(flows);
        }
        let needs_conversion = self
            .typed
            .symbol_type(binding)
            .is_some_and(|expected| self.borrow_needs_nullable_conversion(value, expected));
        let place = if needs_conversion {
            None
        } else {
            actual.map(|id| self.place(id)).transpose()?.flatten()
        };
        let Some(place) = place else {
            let is_this = actual
                .filter(|_| !needs_conversion)
                .map(|id| self.expression_is_this(id))
                .transpose()?
                .unwrap_or(false);
            let (code, message) = if needs_conversion {
                (
                    codes::INVALID_BORROW_CONTRACT,
                    "borrow binding requires existing nullable storage",
                )
            } else if is_this {
                (
                    codes::UNSUPPORTED_BORROW_FLOW,
                    "borrow binding receiver source is not yet proven",
                )
            } else {
                (
                    codes::INVALID_BORROW_CONTRACT,
                    "borrow binding requires a stable source place",
                )
            };
            self.emit_borrow_binding_diagnostic(code, message, value_span)?;
            return Ok(flows);
        };
        let origin = self.canonical_borrow_place(&place, next);
        let root = OwnershipPlace::new(origin.root(), Vec::new());
        let declared = next.borrow_bindings.get(&binding).cloned();
        if declared.is_none_or(|declared| !self.same_cursor_root(declared.root(), root.root())) {
            self.emit_cursor_root_mismatch(binding, value_span)?;
            return Ok(flows);
        }
        if !self.access_cursor_root(&root, value_span, next)? {
            return Ok(flows);
        }
        let source_loan = call.and_then(|call| {
            Some(BorrowSourceLoan {
                call: self.unit_expression(call),
                argument: self.unit_expression(self.borrowed_call_source(call)?),
            })
        });
        self.borrow_results.rebinds.push(BorrowRebindFact {
            binding,
            assignment: self.unit_expression(assignment),
            value: self.unit_expression(value),
            source_loan,
        });
        Ok(flows)
    }

    /// 由 receiver 级游标派生的借用局部也必须保护整个 receiver：游标可能已换到另一个字段，
    /// 只保留首次来源字段会在游标结束后漏掉冲突。
    pub(super) fn inherit_cursor_receiver(
        &self,
        binding: UnitSymbolId,
        parent: UnitSymbolId,
        state: &mut State,
    ) {
        let owner = ActiveLoanOwner::BorrowBinding(parent);
        if !state
            .loans
            .iter()
            .any(|loan| loan.owner == owner && matches!(loan.target, ActiveLoanTarget::This))
        {
            return;
        }
        for loan in &mut state.loans {
            if loan.owner == ActiveLoanOwner::BorrowBinding(binding) {
                loan.target = ActiveLoanTarget::This;
            }
        }
    }

    /// Guide 10「只读游标」末段列出的未支持来源；返回诊断正文。
    fn unsupported_cursor_source(
        &self,
        source: ExpressionId,
        binding: Option<UnitSymbolId>,
        state: &State,
    ) -> Result<Option<&'static str>, OwnershipCheckingError> {
        let expressions = self.parsed.ast().expressions();
        let mut value = source;
        while let Expression::Group { expression } = expressions.get(value)?.payload() {
            value = *expression;
        }
        if matches!(
            expressions.get(value)?.payload(),
            Expression::If { .. } | Expression::When { .. }
        ) {
            return Ok(Some("borrow binding control-flow origin is not yet proven"));
        }
        let ty = binding
            .and_then(|binding| self.typed.symbol_type(binding))
            .or_else(|| self.typed.expression_type(self.unit_expression(source)));
        let call = self.borrow_result_call(source);
        if ty.is_some_and(|ty| self.is_cursor_carrier(ty))
            || self.range_binding_storage(source, call) != BorrowBindingStorage::BorrowedStorage
        {
            return Ok(Some("borrow var cannot yet hold a view or function value"));
        }
        let Some(actual) =
            origin_expression(self.parsed, source, |call| self.borrowed_call_source(call))?
        else {
            return Ok(None);
        };
        let Some(place) = self.place(actual)? else {
            return Ok(None);
        };
        let origin = self.canonical_borrow_place(&place, state);
        let root = origin.root();
        let iterates = self
            .typed
            .sequential_iterations()
            .iter()
            .any(|row| row.binding().symbols().any(|symbol| symbol == root))
            || self
                .typed
                .map_iterations()
                .iter()
                .any(|row| row.bindings().contains(&root));
        if iterates || self.symbol_kind(root) == Some(SymbolKind::ForBinding) {
            return Ok(Some("borrow var iteration source is not yet proven"));
        }
        let closures = state.closures.get(&place.root()).into_iter().flatten();
        if self.has_exclusive_capture(state, closures.copied()) {
            return Ok(Some(
                "borrow binding cannot yet retain an exclusive closure environment",
            ));
        }
        Ok(None)
    }

    /// View 描述符与函数值不是可换绑的既有存储。
    fn is_cursor_carrier(&self, mut ty: UnitTypeId) -> bool {
        loop {
            match self.typed.types().get(ty) {
                Some(UnitTypeKind::Nullable(inner)) => ty = *inner,
                Some(
                    UnitTypeKind::Function { .. }
                    | UnitTypeKind::Intrinsic {
                        constructor: IntrinsicTypeConstructor::View,
                        ..
                    },
                ) => return true,
                _ => return false,
            }
        }
    }

    fn same_cursor_root(&self, left: UnitSymbolId, right: UnitSymbolId) -> bool {
        left == right
            || self.symbol_kind(left) == Some(SymbolKind::Field)
                && self.symbol_kind(right) == Some(SymbolKind::Field)
    }

    fn cursor_loan_target(&self, root: &OwnershipPlace) -> ActiveLoanTarget {
        if self.symbol_kind(root.root()) == Some(SymbolKind::Field) {
            ActiveLoanTarget::This
        } else {
            ActiveLoanTarget::Place(root.clone())
        }
    }

    fn access_cursor_root(
        &mut self,
        root: &OwnershipPlace,
        span: Span,
        state: &mut State,
    ) -> Result<bool, OwnershipCheckingError> {
        if self.symbol_kind(root.root()) == Some(SymbolKind::Field) {
            self.access_this_at(AccessKind::SharedLoan, span, None, state)
        } else {
            self.access_place(root, AccessKind::SharedLoan, span, None, state)
        }
    }

    fn emit_cursor_root_mismatch(
        &mut self,
        binding: UnitSymbolId,
        value: Span,
    ) -> Result<(), OwnershipCheckingError> {
        let mut diagnostic = Diagnostic::new(
            self.sources,
            Severity::Error,
            codes::catalog()?.resolve(codes::INVALID_BORROW_CONTRACT)?,
            "borrow var can only be rebound to a source with the same root",
            value,
        )?;
        let declared = self
            .borrow_results
            .bindings
            .iter()
            .find(|fact| fact.binding == binding)
            .map(|fact| (fact.initializer.expression(), fact.marker));
        if let Some((initializer, marker)) = declared {
            diagnostic.add_label(
                self.sources,
                self.parsed.ast().expressions().get(initializer)?.span(),
                "the cursor's root comes from this source",
            )?;
            diagnostic.add_label(self.sources, marker, "cursor declared here")?;
        }
        self.diagnostics.push(diagnostic);
        Ok(())
    }
}
