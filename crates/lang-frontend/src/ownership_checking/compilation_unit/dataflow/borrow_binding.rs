//! 显式 shared 结果绑定：来源解析、调用 loan 交接、词法 scope 权限恢复。
pub(in crate::ownership_checking::compilation_unit) mod indexed_lexical;
#[cfg(any(test, feature = "loan-observation-test-support"))]
pub(in crate::ownership_checking::compilation_unit) mod indexed_lexical_probe;
use super::{ActiveLoan, ActiveLoanOwner, ActiveLoanTarget};
use super::{Checker, ExpressionUse, Flows, OwnershipCheckingError, State};
use crate::ownership_checking::borrow_result::origin_expression;
use crate::{
    ast::{ExpressionId, StatementId},
    diagnostic::{Diagnostic, Severity, codes},
    name_resolution::UnitSymbolId,
    ownership_checking::{
        BorrowBindingFact, BorrowSourceLoan, LoanKind, UnitLoanTarget as LoanTarget,
        UnitOwnershipPlace as OwnershipPlace,
    },
    parser::{Expression, NameMarker},
    source::Span,
    type_checking::{
        BorrowReturnOrigin, BuiltinType, ExpressionCategory, IntrinsicTypeConstructor,
        ParameterMode, UnitCallTarget, UnitExpressionId, UnitTypeKind,
    },
};

/// Scope-local positions into the checker's append-only publication. The
/// movement/borrow state is still authoritative and every active row must match.
pub(super) struct LastUseBindingRows {
    cursor: usize,
    positions: std::collections::BTreeMap<super::UnitSymbolId, usize>,
}

impl LastUseBindingRows {
    pub(super) fn new(cursor: usize) -> Self {
        Self {
            cursor,
            positions: Default::default(),
        }
    }

    fn refresh(&mut self, checker: &Checker<'_>) -> bool {
        let facts = &checker.borrow_results.bindings;
        let Some(added) = facts.get(self.cursor..) else {
            self.positions.clear();
            self.cursor = facts.len();
            return false;
        };
        for (offset, fact) in added.iter().enumerate() {
            checker.observe_last_use_binding_row();
            self.positions
                .entry(fact.binding)
                .or_insert(self.cursor + offset);
        }
        self.cursor = facts.len();
        true
    }
}

impl Checker<'_> {
    pub(super) fn borrow_result_call(&self, expression: ExpressionId) -> Option<ExpressionId> {
        crate::ownership_checking::borrow_result::borrow_result_call(
            self.parsed,
            expression,
            |call| {
                self.borrowed_call_source_operand(call).is_some()
                    || self.borrowed_call_implicit_this(call).is_some()
            },
        )
    }

    pub(super) fn canonical_borrow_place(
        &self,
        place: &OwnershipPlace,
        state: &State,
    ) -> OwnershipPlace {
        let Some(origin) = state.borrow_bindings.get(&place.root()) else {
            return place.clone();
        };
        // 父结果的来源 lease 可能覆盖 callee 内部投影；保持该 lease，不伪造 payload 地址。
        origin.clone()
    }

    pub(super) fn check_borrow_binding(
        &mut self,
        name: NameMarker,
        initializer: ExpressionId,
        marker: Span,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        let private_indexed =
            indexed_lexical_probe::observe(self, name, initializer, marker, &state);
        let ordinary_indexed = if self.constant_control || self.conditional_slots {
            None
        } else {
            #[cfg(any(test, feature = "loan-observation-test-support"))]
            let watching = indexed_lexical_probe::watching(self);
            #[cfg(not(any(test, feature = "loan-observation-test-support")))]
            let watching = false;
            (!watching)
                .then(|| {
                    indexed_lexical::candidate(
                        self,
                        self.indexed_lexical_index?,
                        name,
                        initializer,
                        &state,
                    )
                })
                .flatten()
        };
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        let indexed_lexical = ordinary_indexed.or(private_indexed);
        #[cfg(not(any(test, feature = "loan-observation-test-support")))]
        let indexed_lexical = ordinary_indexed;
        // 循环体内的借用局部每轮建立，按受限 last-use 或作用域退出结束，不跨过所属循环的下一轮
        // 入口（Guide v0.94 R-loop，SPEC-1021）。来源为循环 binding 时只接受顺序容器的单名称
        // element；其余循环 binding 来源仍以 L0164 拒绝。专用的 fresh/no-carry 证明照旧优先。
        let selected_fresh =
            super::fresh_list_body::allows(self, name, initializer, marker, &state);
        if !selected_fresh
            && !self.no_carry_allows(name, initializer, marker)
            && self.loop_spans.contains(self.parsed, marker)
            && !self.loop_borrow_source_supported(initializer, &state)?
        {
            self.emit_borrow_binding_diagnostic(
                codes::UNSUPPORTED_BORROW_FLOW,
                "borrow result loop source is not yet proven",
                marker,
            )?;
            return Ok(Flows::next(state));
        }
        if matches!(
            self.parsed.ast().expressions().get(initializer)?.payload(),
            Expression::If { .. } | Expression::When { .. }
        ) {
            self.emit_borrow_binding_diagnostic(
                codes::UNSUPPORTED_BORROW_FLOW,
                "borrow binding control-flow origin is not yet proven",
                marker,
            )?;
            return Ok(Flows::next(state));
        }
        let call = self.borrow_result_call(initializer);
        let actual = origin_expression(self.parsed, initializer, |call| {
            self.borrowed_call_source(call)
        })?;
        // Borrow-return calls check the actual source after earlier arguments run.
        if call.is_none()
            && let Some(actual) = actual
            && let Some(place) = self.place(actual)?
            && self.has_exclusive_capture(
                &state,
                state
                    .closures
                    .get(&place.root())
                    .into_iter()
                    .flatten()
                    .copied(),
            )
        {
            self.emit_borrow_binding_diagnostic(
                codes::UNSUPPORTED_BORROW_FLOW,
                "borrow binding cannot yet retain an exclusive closure environment",
                marker,
            )?;
            return Ok(Flows::next(state));
        }
        let before = self.diagnostics.len();
        let inline_scope = call.and_then(|carrier| {
            let binding = *self.marker_symbol(name)?;
            self.inline_range_binding_scope(binding, initializer, carrier, &state)
        });
        let saved_inline = inline_scope.map(|scope| self.inline_range.replace(scope));
        let selected_nested =
            self.enter_exact_nested_local_binding(marker, name, initializer, actual, &state);
        // The result-call query traverses only Group wrappers; the custody
        // gate independently checks the exact declared initializer and endpoint.
        let nested_range_binding = call.is_some_and(|carrier| {
            super::inline_range_custody::nested_range_binding::arm(
                self, name, carrier, actual, &state,
            )
        });
        let previous = std::mem::replace(&mut self.allowed_borrow_call, call);
        let loan_start = self.loans.len();
        let checked = if let Some(site) = indexed_lexical {
            self.check_expression(
                site.address.expression().expression(),
                state,
                ExpressionUse::Place {
                    parameter_span: None,
                },
            )
        } else {
            self.check_expression(initializer, state, ExpressionUse::Read)
        };
        self.allowed_borrow_call = previous;
        let pair_inline = nested_range_binding
            .then(|| super::inline_range_custody::nested_range_binding::disarm(self))
            .flatten();
        let nested_pair = selected_nested.and_then(|(prior, outer)| {
            self.restore_nested_borrow_return(prior);
            self.nested_borrow_returns.pair(outer).cloned()
        });

        let inline = saved_inline.and_then(|previous| {
            // When a child consumes an anonymous parent, the parent's inline
            // loan belongs to that immediate call, not to this child binding.
            std::mem::replace(&mut self.inline_range, previous)
                .filter(|scope| scope.carrier == initializer)
                .and_then(|scope| scope.loan)
        });
        let inline = inline.or(pair_inline);
        let mut flows = checked?;
        if self.diagnostics.len() != before {
            return Ok(flows);
        }
        let Some(next) = flows.next.as_mut() else {
            return Ok(flows);
        };
        let Some(binding) = self.marker_symbol(name).copied() else {
            return Ok(flows);
        };
        let needs_conversion = self
            .typed
            .symbol_type(binding)
            .is_some_and(|expected| self.borrow_needs_nullable_conversion(initializer, expected));
        if needs_conversion && let Some(call) = call {
            // A rejected binding does not take over the initializer's source loan.
            next.loans
                .retain(|loan| loan.owner != ActiveLoanOwner::Call(self.unit_expression(call)));
        }
        let is_this_origin = !needs_conversion
            && actual
                .map(|origin| self.expression_is_this(origin))
                .transpose()?
                .unwrap_or(false);
        let place = actual
            .map(|origin| self.place(origin))
            .transpose()?
            .flatten();
        let place = indexed_lexical
            .map(|site| OwnershipPlace::new(site.owner, Vec::new()))
            .or(place);
        let Some(place) = place.filter(|_| !needs_conversion) else {
            if is_this_origin && let Some(call) = call {
                next.loans
                    .retain(|loan| loan.owner != ActiveLoanOwner::Call(self.unit_expression(call)));
            }
            let (code, message) = if needs_conversion {
                (
                    codes::INVALID_BORROW_CONTRACT,
                    "borrow binding requires existing nullable storage",
                )
            } else if is_this_origin {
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
            self.emit_borrow_binding_diagnostic(code, message, marker)?;
            return Ok(flows);
        };
        let storage = self.range_binding_storage(initializer, call);
        use crate::ownership_checking::BorrowBindingStorage;
        let parent = next
            .borrow_bindings
            .contains_key(&place.root())
            .then_some(place.root())
            .filter(|&parent| {
                storage != BorrowBindingStorage::NewRangeDescriptor
                    // A new Range does not retain parent View metadata. However, a
                    // named borrowed storage operand supplies its actual source
                    // loan, which must stay alive until the new Range ends.
                    || place.is_root()
                        && self.borrow_results.bindings.iter().any(|fact| {
                            fact.binding == parent && fact.storage == BorrowBindingStorage::BorrowedStorage
                        })
            });
        let origin = self.canonical_borrow_place(&place, next);
        let source_loan = call.and_then(|call| {
            let argument = self.borrowed_call_source(call)?;
            self.loans
                .iter()
                .find(|loan| {
                    loan.call() == self.unit_expression(call)
                        && loan.argument() == self.unit_expression(argument)
                        && loan.kind() == LoanKind::Shared
                })
                .map(|_| BorrowSourceLoan {
                    call: self.unit_expression(call),
                    argument: self.unit_expression(argument),
                })
        });
        if call.is_some() && source_loan.is_none() {
            self.emit_borrow_binding_diagnostic(
                codes::UNSUPPORTED_BORROW_FLOW,
                "borrow binding has no proven source loan",
                marker,
            )?;
            return Ok(flows);
        }
        // 原来源调用 loan 在同一交接边改由结果持有；无关参数已经在 CallReturn 结束。
        if let Some(source) = source_loan {
            let source_span = self
                .loans
                .iter()
                .find(|loan| loan.call() == source.call && loan.argument() == source.argument)
                .map(|loan| loan.begin_span());
            if let Some(upstream) = inline.as_ref() {
                let incoming = next.loans.iter().filter(|loan| {
                    loan.owner == ActiveLoanOwner::Call(source.call)
                        && matches!(&loan.target, ActiveLoanTarget::Place(place) if place == &origin)
                        && loan.kind == LoanKind::Shared
                        && !loan.reserved
                });
                let source_count = incoming
                    .clone()
                    .filter(|loan| Some(loan.origin) == source_span)
                    .count();
                if !matches!(&upstream.target, LoanTarget::Place(place) if place == &origin)
                    || upstream.source.call() != source.argument()
                    || source_span == Some(upstream.begin)
                    || source_count != 1
                    || incoming
                        .filter(|loan| loan.origin == upstream.begin)
                        .count()
                        != 1
                {
                    self.emit_borrow_binding_diagnostic(
                        codes::UNSUPPORTED_BORROW_FLOW,
                        "range binding cannot identify both actual source loans",
                        marker,
                    )?;
                    return Ok(flows);
                }
            }
            let nested_upstream = nested_pair.as_ref().and_then(|[parent, child]| {
                if child.call() != source.call
                    || child.argument() != source.argument
                    || source_span != Some(child.begin_span())
                {
                    return None;
                }
                let authentic = |span| {
                    next.loans.iter().filter(|loan| {
                        loan.owner == ActiveLoanOwner::Call(source.call)
                            && loan.origin == span
                            && matches!(&loan.target, ActiveLoanTarget::Place(place) if place == &origin)
                            && loan.kind == LoanKind::Shared
                            && !loan.reserved
                    }).count() == 1
                };
                (authentic(parent.begin_span()) && authentic(child.begin_span()))
                    .then_some(parent.begin_span())
            });
            if selected_nested.is_some() && nested_upstream.is_none() {
                self.emit_borrow_binding_diagnostic(
                    codes::UNSUPPORTED_BORROW_FLOW,
                    "selected nested binding has no authenticated two-loan handoff",
                    marker,
                )?;
                return Ok(flows);
            }
            let nested_upstream = nested_upstream.or_else(|| {
                super::inline_range_custody::nested_range_binding::bind_extra(self, binding, next)
            });
            let mut transferred = false;
            for loan in &mut next.loans {
                if loan.owner == ActiveLoanOwner::Call(source.call)
                    && Some(loan.origin) == nested_upstream
                {
                    loan.owner = ActiveLoanOwner::BorrowBinding(binding);
                    continue;
                }
                if loan.owner == ActiveLoanOwner::Call(source.call)
                    && Some(loan.origin) == source_span
                {
                    #[cfg(test)]
                    let call_loan = loan.clone();
                    loan.owner = ActiveLoanOwner::BorrowBinding(binding);
                    #[cfg(test)]
                    super::tests::borrow_binding_origin_probe::handoff(
                        source.argument(),
                        call_loan,
                        loan,
                    );
                    transferred = true;
                } else if loan.owner == ActiveLoanOwner::Call(source.call)
                    && inline
                        .as_ref()
                        .is_some_and(|upstream| upstream.begin == loan.origin)
                    && matches!(&loan.target, ActiveLoanTarget::Place(place) if place == &origin)
                    && loan.kind == LoanKind::Shared
                    && !loan.reserved
                {
                    loan.owner = ActiveLoanOwner::BorrowBinding(binding);
                }
            }
            if !transferred {
                self.emit_borrow_binding_diagnostic(
                    codes::UNSUPPORTED_BORROW_FLOW,
                    "borrow source loan handoff is not proven",
                    marker,
                )?;
                return Ok(flows);
            }
        } else if self.access_place(&origin, super::AccessKind::SharedLoan, marker, None, next)? {
            next.loans.push(ActiveLoan {
                owner: ActiveLoanOwner::BorrowBinding(binding),
                target: ActiveLoanTarget::Place(origin.clone()),
                kind: LoanKind::Shared,
                reserved: false,
                origin: marker,
            });
        }
        self.inherit_cursor_receiver(binding, place.root(), next);
        next.borrow_bindings.insert(binding, origin.clone());
        next.non_owning.insert(binding, marker);
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        if crate::ownership_checking::research_borrow_frame::is_capturing() {
            crate::ownership_checking::research_borrow_frame::acquired(
                binding,
                next.borrow_bindings.get(&binding),
                next.non_owning.get(&binding),
                next.loans
                    .iter()
                    .filter(|loan| loan.owner == ActiveLoanOwner::BorrowBinding(binding))
                    .cloned()
                    .collect(),
            );
        }
        self.mark_available(name, next);
        let fact = BorrowBindingFact {
            binding,
            initializer: self.unit_expression(initializer),
            storage,
            origin: LoanTarget::Place(origin),
            parent,
            source_loan,
            upstream_range_source: inline.map(|loan| loan.source),
            marker,
            cursor: false,
        };
        if !self
            .borrow_results
            .bindings
            .iter()
            .any(|prior| prior.binding == binding)
        {
            if let Some(trace) = self.indexed_binding_trace(&fact, loan_start, next) {
                self.borrow_results.indexed_binding_traces.push(trace);
            }
            #[cfg(any(test, feature = "loan-observation-test-support"))]
            if let Some(site) = private_indexed {
                indexed_lexical_probe::committed(self, site, &fact, next);
            }
            if let Some(site) = ordinary_indexed {
                let valid = indexed_lexical::committed_matches(site, &fact, next);
                indexed_lexical::record_commit(self, site, valid);
            }
            self.borrow_results.bindings.push(fact);
        } else if let Some(site) = ordinary_indexed {
            indexed_lexical::record_commit(self, site, false);
        }
        self.no_carry_acquired(binding, next);
        Ok(flows)
    }

    // No speculative/replayed call evaluation: the input window contains only
    // loans acquired while evaluating this initializer on its checked edge.
    fn indexed_binding_trace(
        &self,
        fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, LoanTarget>,
        loan_start: usize,
        next: &State,
    ) -> Option<
        crate::ownership_checking::borrow_result::IndexedBorrowBindingTrace<
            UnitExpressionId,
            UnitSymbolId,
            LoanTarget,
        >,
    > {
        use crate::ownership_checking::BorrowBindingStorage;
        use crate::ownership_checking::borrow_result::IndexedBorrowBindingTrace;

        let source = fact.source_loan?;
        let LoanTarget::Place(origin) = &fact.origin else {
            return None;
        };
        if fact.storage != BorrowBindingStorage::BorrowedStorage
            || fact.parent.is_some()
            || fact.upstream_range_source.is_some()
            || !origin.is_root()
            || fact.binding.source_unit() != self.source_unit
            || fact.initializer.source_unit() != self.source_unit
            || source.call.source_unit() != self.source_unit
            || source.argument.source_unit() != self.source_unit
            || origin.root().source_unit() != self.source_unit
            || !self.entered_calls.contains(&source.call)
            || self.call_dispatch.get(&source.call) != Some(&true)
            || self.typed.expression_falls_through(source.call) != Some(true)
        {
            return None;
        }
        let call = self.typed.call(source.call)?;
        let UnitCallTarget::Declaration(callee) = call.target() else {
            return None;
        };
        let callable = self.typed.signatures().declaration(callee)?.callable()?;
        let return_contract = call.borrow_return()?;
        let BorrowReturnOrigin::Parameter(parameter) = return_contract.origin() else {
            return None;
        };
        let formal = callable.parameters().get(parameter)?;
        let parameter_type = formal.ty();
        let Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::List,
            ..
        }) = self.typed.types().get(parameter_type)
        else {
            return None;
        };
        if !call.instance().type_arguments().is_empty()
            || call.receiver().is_some()
            || callable.receiver().is_some()
            || !callable.has_body()
            || callable.borrow_return() != Some(return_contract)
            || callable.return_type() != call.return_type()
            || formal.mode() != ParameterMode::Borrow
            || Some(call.return_type()) != self.typed.types().builtin(BuiltinType::String)
            || self.typed.symbol_type(fact.binding) != Some(call.return_type())
        {
            return None;
        }
        let Expression::Call { arguments, .. } = self
            .parsed
            .ast()
            .expressions()
            .get(source.call.expression())
            .ok()?
            .payload()
        else {
            return None;
        };
        let mut mapped = call
            .arguments()
            .iter()
            .filter(|arg| arg.parameter_index() == parameter);
        let mapping = mapped.next()?;
        if mapped.next().is_some()
            || mapping.mode() != ParameterMode::Borrow
            || mapping.category() != ExpressionCategory::Place
            || mapping.crosses_thread()
            || mapping.parameter_type() != parameter_type
            || self.typed.expression_type(source.argument) != Some(parameter_type)
            || self.unit_expression(arguments.get(mapping.argument_index())?.value)
                != source.argument
        {
            return None;
        }
        let mut acquired = self
            .loans
            .get(loan_start..)?
            .iter()
            .filter(|loan| loan.call() == source.call && loan.argument() == source.argument);
        let loan = acquired.next()?;
        if acquired.next().is_some()
            || loan.kind() != LoanKind::Shared
            || loan.target() != &fact.origin
            || loan.parameter_span() != Some(formal.span())
        {
            return None;
        }
        let mut transferred = next
            .loans
            .iter()
            .filter(|loan| loan.owner == ActiveLoanOwner::BorrowBinding(fact.binding));
        let active = transferred.next()?;
        if transferred.next().is_some()
            || active.kind != LoanKind::Shared
            || active.reserved
            || active.origin != loan.begin_span()
            || !matches!(&active.target, ActiveLoanTarget::Place(place) if place == origin)
        {
            return None;
        }
        let caller = self.indexed_caller_item?;
        Some(IndexedBorrowBindingTrace {
            caller,
            caller_declaration: self.indexed_caller_declaration(caller)?,
            binding: fact.binding,
            initializer: fact.initializer,
            callee,
            source,
            origin: fact.origin.clone(),
            begin: loan.begin_span(),
        })
    }

    #[inline]
    fn observe_last_use_binding_row(&self) {
        #[cfg(test)]
        self.test_state
            .last_use_binding_visits
            .set(self.test_state.last_use_binding_visits.get() + 1);
    }

    pub(super) fn end_last_borrow_uses(
        &mut self,
        statement: StatementId,
        uses: Option<
            &crate::ownership_checking::borrow_last_use::StraightLineBorrowUses<
                crate::name_resolution::UnitSymbolId,
            >,
        >,
        inherited: &std::collections::BTreeSet<crate::name_resolution::UnitSymbolId>,
        scoped_rows: Option<&mut LastUseBindingRows>,
        flows: &mut Flows,
    ) {
        let Some(future) = uses.and_then(|uses| uses.after(statement)) else {
            return;
        };
        let Some(state) = flows.next.as_mut() else {
            return;
        };
        let active: std::collections::BTreeSet<_> = state.borrow_bindings.keys().copied().collect();
        let facts = &self.borrow_results.bindings;
        // Rows are appended only once per symbol when the binding is formed.
        // Assignment rollback modifies call/range-use tables, not this table;
        // Unit publication sorting occurs after the checker finishes.
        let scoped = scoped_rows.and_then(|rows| {
            let complete = rows.refresh(self)
                && active.iter().all(|symbol| {
                    rows.positions.get(symbol).is_some_and(|&position| {
                        self.observe_last_use_binding_row();
                        facts
                            .get(position)
                            .is_some_and(|fact| fact.binding == *symbol)
                    })
                });
            complete.then_some(rows)
        });
        let dead = crate::ownership_checking::borrow_last_use::dead_bindings(
            &active,
            inherited,
            future,
            |symbol| {
                if let Some(rows) = &scoped {
                    self.observe_last_use_binding_row();
                    facts[*rows.positions.get(&symbol)?].parent
                } else {
                    facts
                        .iter()
                        .find(|fact| {
                            self.observe_last_use_binding_row();
                            fact.binding == symbol
                        })
                        .and_then(|fact| fact.parent)
                }
            },
        );
        // Creation order is a topological order: every parent preceded its child.
        let ended = if let Some(rows) = scoped {
            let mut ended = dead.into_iter().collect::<Vec<_>>();
            ended.sort_unstable_by_key(|binding| std::cmp::Reverse(rows.positions[binding]));
            ended
        } else {
            facts
                .iter()
                .rev()
                .filter(|fact| {
                    self.observe_last_use_binding_row();
                    dead.contains(&fact.binding)
                })
                .map(|fact| fact.binding)
                .collect()
        };
        for binding in ended {
            let no_carry_end = self.no_carry_removing(binding, statement, state);
            #[cfg(any(test, feature = "loan-observation-test-support"))]
            let removal = crate::ownership_checking::research_borrow_frame::removing(
                binding,
                &state.borrow_bindings,
                &state.non_owning,
                &state.loans,
                |loan| loan.owner == ActiveLoanOwner::BorrowBinding(binding),
            );
            state.borrow_bindings.remove(&binding);
            state.non_owning.remove(&binding);
            #[cfg(test)]
            let before = super::tests::borrow_binding_origin_probe::before(
                &state.loans,
                ActiveLoanOwner::BorrowBinding(binding),
            );
            state
                .loans
                .retain(|loan| loan.owner != ActiveLoanOwner::BorrowBinding(binding));
            #[cfg(test)]
            super::tests::borrow_binding_origin_probe::after_binding_end(
                before,
                &state.loans,
                crate::type_checking::UnitStatementId::new(self.source_unit, statement),
            );
            #[cfg(any(test, feature = "loan-observation-test-support"))]
            crate::ownership_checking::research_borrow_frame::removed(
                removal,
                statement,
                &state.borrow_bindings,
                &state.non_owning,
                &state.loans,
            );
            self.borrow_results
                .ends
                .push(crate::ownership_checking::BorrowBindingEndFact {
                    binding,
                    point: crate::ownership_checking::UnitDropPoint::AfterStatement(
                        crate::type_checking::UnitStatementId::new(self.source_unit, statement),
                    ),
                });
            self.no_carry_removed(no_carry_end, state);
        }
    }

    pub(super) fn check_borrow_scope(
        &mut self,
        scope: StatementId,
        elements: &[StatementId],
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let parents = Self::borrow_scope_parents(&state);
        let locals = self.scope_locals(elements)?;
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        let frame = if crate::ownership_checking::research_borrow_frame::is_capturing() {
            let snapshot = self.resource_snapshot(&state);
            let simple = self.simple_resources(&snapshot);
            crate::ownership_checking::research_borrow_frame::begin(
                (
                    crate::ownership_checking::research_borrow_frame::BorrowFrameChecker::Unit,
                    Some(self.source_unit),
                ),
                self.parsed,
                scope,
                &snapshot,
                simple,
                |call, initializer| self.research_direct_string_call(call, initializer),
                |name| {
                    use crate::ownership_checking::research_borrow_frame::Name;
                    match name {
                        Name::Declaration(marker) => self.marker_symbol(marker).copied(),
                        Name::Reference(span) => self.reference_symbol(span),
                    }
                    .map(Into::into)
                },
            )
        } else {
            None
        };
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        let checkpoint = (self.borrow_results.ends.len(), self.diagnostics.len());
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        let body_ticket = self.research_zero_body_enter(scope, &state);
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        let consumer_body = self.research_body_enter(scope, &state);
        let no_carry_scope = self.no_carry_claim(scope, &state);
        let site = self.guarded_capture_site(scope, elements, &state);
        let previous = self.guarded_capture_site;
        if site.is_some() {
            self.guarded_capture_site = site;
        }
        let alias = self.enter_conditional_alias(scope, elements);
        let previous_pick = self.begin_previous_pick(scope, elements);
        let choice = self.enter_replacement_choice(scope, elements);
        let checked = self.check_elements(elements, state);
        self.finish_conditional_alias(alias, &checked);
        self.finish_previous_pick(previous_pick, &checked);
        self.finish_replacement_choice(choice, &checked);
        self.guarded_capture_site = previous;
        self.finish_guarded_capture_scope(site, &checked);
        let mut flows = checked?;
        self.no_carry_close(scope, no_carry_scope, &flows)?;
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        self.research_zero_body_close(body_ticket, &flows);
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        self.research_body_close(consumer_body, &flows);
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        if frame.is_some() {
            let ends = self.borrow_results.ends[checkpoint.0..]
                .iter()
                .map(|end| {
                    (
                        end.binding,
                        match end.point {
                            crate::ownership_checking::UnitDropPoint::AfterStatement(id) => {
                                Some(id.statement())
                            }
                            _ => None,
                        },
                    )
                })
                .collect::<Vec<_>>();
            let exit = flows
                .next
                .as_ref()
                .map(|state| self.resource_snapshot(state));
            crate::ownership_checking::research_borrow_frame::finish(
                frame,
                exit.as_ref(),
                flows.breaks.is_none()
                    && flows.continues.is_none()
                    && self.diagnostics.len() == checkpoint.1,
                &ends,
            );
        }
        self.check_scope_exit_loans(&locals, None, &mut flows)?;
        self.restore_borrow_scope(&parents, &mut flows);
        Ok(flows)
    }

    pub(super) fn restore_borrow_scope(
        &self,
        parents: &std::collections::BTreeSet<crate::name_resolution::UnitSymbolId>,
        flows: &mut Flows,
    ) {
        for state in flows.states_mut() {
            Self::project_borrow_scope_state(parents, state);
        }
        self.release_unborrowed_closures(flows);
    }

    /// 作用域打开时已有的借用局部，含只剩 loan 的绑定（它在某条已合流的路径上先结束）。
    pub(super) fn borrow_scope_parents(
        state: &State,
    ) -> std::collections::BTreeSet<crate::name_resolution::UnitSymbolId> {
        Self::held_borrow_bindings(state).collect()
    }

    fn held_borrow_bindings(
        state: &State,
    ) -> impl Iterator<Item = crate::name_resolution::UnitSymbolId> {
        let loans = state.loans.iter().filter_map(|loan| match loan.owner {
            ActiveLoanOwner::BorrowBinding(symbol) => Some(symbol),
            _ => None,
        });
        state.borrow_bindings.keys().copied().chain(loans)
    }

    /// Remove lexical borrow bindings not present when this scope opened.
    /// Jump states merge before the scope closes, so a binding declared between two `break`s may
    /// survive only as a loan. This projection only mutates the passed state and publishes no facts.
    pub(super) fn project_borrow_scope_state(
        parents: &std::collections::BTreeSet<crate::name_resolution::UnitSymbolId>,
        state: &mut State,
    ) {
        let ended = Self::held_borrow_bindings(state)
            .filter(|symbol| !parents.contains(symbol))
            .collect::<Vec<_>>();
        for symbol in ended {
            state.borrow_bindings.remove(&symbol);
            state.non_owning.remove(&symbol);
            state
                .loans
                .retain(|loan| loan.owner != ActiveLoanOwner::BorrowBinding(symbol));
        }
    }

    pub(super) fn emit_borrow_binding_diagnostic(
        &mut self,
        code: &'static str,
        message: &'static str,
        span: Span,
    ) -> Result<(), OwnershipCheckingError> {
        self.diagnostics.push(Diagnostic::new(
            self.sources,
            Severity::Error,
            codes::catalog()?.resolve(code)?,
            message,
            span,
        )?);
        Ok(())
    }
}
