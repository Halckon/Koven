//! Check each actual block statement and end independently proved last uses.
use super::*;
use crate::{
    ownership_checking::UnitClosureCaptureSource,
    parser::VariableKind,
    type_checking::{Copyability, UnitTypeKind},
};

impl Checker<'_> {
    // Exact declarations in this block whose storage cannot relay a borrow.
    // Use completed type facts, not the traversal's partial variable ledger.
    fn straight_line_scalar_capture_slots(
        &self,
        elements: &[StatementId],
    ) -> std::collections::BTreeMap<
        crate::name_resolution::UnitSymbolId,
        crate::type_checking::UnitTypeId,
    > {
        let ast = self.parsed.ast();
        elements
            .iter()
            .filter_map(|&statement| {
                let Statement::LocalVariable { declaration } =
                    ast.statements().get(statement).ok()?.payload()
                else {
                    return None;
                };
                let Item::Variable {
                    name,
                    kind: VariableKind::Var,
                    initializer,
                    ..
                } = ast.items().get(*declaration).ok()?.payload()
                else {
                    return None;
                };
                let &symbol = self.marker_symbol(*name)?;
                let ty = self.typed.symbol_type(symbol)?;
                (matches!(self.typed.types().get(ty), Some(UnitTypeKind::Builtin(_)))
                    && self.typed.copyability(ty) == Copyability::Copyable
                    && self
                        .typed
                        .expression_falls_through(self.unit_expression(*initializer))
                        == Some(true))
                .then_some((symbol, ty))
            })
            .collect()
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn check_element_prefix(
        &mut self,
        elements: &[StatementId],
        prefix_len: usize,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let inherited: std::collections::BTreeSet<_> =
            state.borrow_bindings.keys().copied().collect();
        let closed_if = inherited
            .is_empty()
            .then(|| self.closed_range_join(elements))
            .flatten();
        let terminal_move = closed_if.and_then(|(_, movement)| movement);
        let closed_if = closed_if.map(|(control, _)| control);
        let closed_for = inherited
            .is_empty()
            .then(|| self.closed_range_for_reuse(elements))
            .flatten();
        let closed = closed_if.or(closed_for);
        let replacement_arm = closed_if.and_then(|(_, _, _, binding, root, control, _, _)| {
            self.range_join_replacement(control, binding, root)
        });
        let independent_arm = closed_if.and_then(|(_, _, _, binding, root, control, _, _)| {
            self.range_join_independent(control, binding, root)
        });
        let mut independent_proven = None;
        let mut replacement_proven = replacement_arm.is_none();
        let closed_scope = closed.as_ref().map(|(choice, condition, observe, ..)| {
            (*choice, *condition, std::slice::from_ref(observe))
        });
        let pair = (prefix_len == elements.len() && inherited.is_empty() && closed_scope.is_none())
            .then(|| named_range_pair::Site::recognize(self, elements))
            .flatten();
        let alias = (prefix_len == elements.len()
            && inherited.is_empty()
            && closed_scope.is_none()
            && pair.is_none()
            && self.alias_range_replacement.is_none())
        .then(|| super::alias_range_replacement::Site::recognize(self, elements))
        .flatten();
        let mut alias_proven = false;
        let closed_scope = closed_scope.or_else(|| {
            pair.as_ref()
                .map(|site| (site.control, site.condition, site.observe.as_slice()))
        });
        let closed_scope = closed_scope.or_else(|| {
            alias.as_ref().map(|site| {
                (
                    site.control_statement,
                    site.condition,
                    site.observe.as_slice(),
                )
            })
        });
        let scalar_slots = std::cell::OnceCell::new();
        let uses = crate::ownership_checking::borrow_last_use::StraightLineBorrowUses::build_with_closed_control(
            self.parsed,
            elements,
            |id| self.place(id).map(|place| place.map(|p| p.root())),
            closed_scope,
            |statement, initializer| {
                let statement = crate::type_checking::UnitStatementId::new(self.source_unit, statement);
                let initializer = self.unit_expression(initializer);
                self.typed.destructuring(statement).is_some_and(|split| {
                    split.is_reachable()
                        && self.typed.expression_type(initializer) == Some(split.source_type())
                        && self.typed.expression_falls_through(initializer) == Some(true)
                })
            },
            |elvis, left, right| {
                [elvis, left, right].into_iter().all(|expression| {
                    let expression = self.unit_expression(expression);
                    self.typed.expression_falls_through(expression) == Some(true)
                        && self.typed.expression_type(expression).is_some_and(|ty| {
                            self.typed.copyability(ty) == crate::type_checking::Copyability::Copyable
                        })
                })
            },
            |lambda| {
                let id = self.unit_expression(lambda);
                if self.typed.expression_falls_through(id) != Some(true) {
                    return false;
                }
                let mut captures = self.captures_of(lambda).peekable();
                if captures.peek().is_none() {
                    return false;
                }
                let local_scalar_slots = scalar_slots
                    .get_or_init(|| self.straight_line_scalar_capture_slots(elements));
                captures.all(|capture| {
                        capture.lambda() == id
                            && match capture.source() {
                                UnitClosureCaptureSource::Symbol(symbol) => {
                                    local_scalar_slots.get(&symbol) == Some(&capture.ty())
                                }
                                UnitClosureCaptureSource::This => false,
                            }
                })
            },
        )?;
        let first_binding = self.borrow_results.bindings.len();
        let (first_cut, diagnostics_before_pair) =
            (self.borrow_results.ends.len(), self.diagnostics.len());
        let mut scoped_rows = (uses.is_some() && inherited.is_empty())
            .then(|| super::super::borrow_binding::LastUseBindingRows::new(first_binding));
        let mut flows = Flows::next(state);
        let elements = &elements[..prefix_len];
        let mut conditional_for = None;
        for (index, &element) in elements.iter().enumerate() {
            let Some(next) = flows.next.take() else {
                break;
            };
            let watch = conditional_for.take().or_else(|| {
                self.recognize_conditional_for(element, elements.get(index + 1).copied(), &next)
            });
            let prior_watch = watch.map(|watch| self.conditional_for_escape.replace(watch));
            let previous_while = index
                .checked_sub(1)
                .and_then(|i| self.recognize_conditional_while(elements[i], element, &next))
                .map(|site| self.conditional_while_zero.replace(site));
            let checked = if let Some(site) = alias
                .as_ref()
                .filter(|site| site.control_statement == element)
            {
                let prior = self.alias_range_replacement.replace(site.clone());
                let checked = self.check_statement(element, next);
                alias_proven = self
                    .alias_range_replacement
                    .take()
                    .is_some_and(|site| site.proven);
                self.alias_range_replacement = prior;
                checked
            } else {
                self.check_range_join_element(
                    element,
                    next,
                    closed_if.is_some_and(|(statement, ..)| element == statement),
                    (&independent_arm, &replacement_arm),
                    (&mut independent_proven, &mut replacement_proven),
                )
            };
            if let Some(prior) = prior_watch {
                conditional_for = std::mem::replace(&mut self.conditional_for_escape, prior)
                    .filter(|watch| {
                        watch.awaits_loop(crate::type_checking::UnitStatementId::new(
                            self.source_unit,
                            element,
                        ))
                    });
            }
            if let Some(prior) = previous_while {
                self.conditional_while_zero = prior;
            }
            let mut checked = checked?;
            self.conditional_alias_statement(element, &checked);
            self.replacement_choice.observe_statement(element, &checked);
            // The typed candidate never manufactures a source receipt. Only a
            // published new Range descriptor for this exact local root can shorten.
            let proved = closed.is_none_or(|(_, _, observe, binding, root, ..)| {
                element == observe
                    && self.verified_closed_range_binding(first_binding, binding, root)
            }) && replacement_proven
                && (independent_arm.is_none() || independent_proven.is_some())
                && closed_for.is_none_or(|(loop_statement, source, _, binding, root, ..)| {
                    self.verified_closed_range_loop(loop_statement, source, binding, root, &checked)
                });
            let proved = proved
                && pair.as_ref().is_none_or(|site| {
                    site.can_end(self, element, first_binding, first_cut, &checked)
                });
            let proved = proved
                && alias.as_ref().is_none_or(|site| {
                    alias_proven
                        && site.observe == [element]
                        && checked
                            .next
                            .as_ref()
                            .is_some_and(|state| site.loans(self, state).is_some())
                });
            let first_end = self.borrow_results.ends.len();
            self.end_last_borrow_uses(
                element,
                uses.as_ref().filter(|_| proved),
                &inherited,
                scoped_rows.as_mut(),
                &mut checked,
            );
            self.release_unborrowed_closures(&mut checked);
            if proved
                && let Some(site) = &alias
                && let Some(candidate) =
                    site.candidate(self, &self.borrow_results.ends[first_end..])
            {
                self.borrow_results.alias_range_replacements.push(candidate);
            }
            super::super::fresh_list_body::observe_guarded_read(self, element, &checked);
            if let Some((_, _, observe, binding, root, control, consume, moved)) = closed_if
                && element == observe
                && let [end] = &self.borrow_results.ends[first_end..]
                && end.binding() == binding
            {
                let terminal = terminal_move
                    .map(|(exit, _)| exit)
                    .or_else(|| self.closed_range_join_return(control));
                self.borrow_results.closed_range_joins.push(
                    crate::ownership_checking::borrow_result::ClosedRangeJoin {
                        control: self.unit_expression(control),
                        terminal: terminal.map(|id| self.unit_expression(id)),
                        terminal_move: terminal_move.map(|(_, movement)| movement),
                        continuing_move: independent_proven,
                        binding,
                        root,
                        end: end.point(),
                        consume: self.unit_expression(consume),
                        consumed_operand: self.unit_expression(moved),
                    },
                );
            }
            if let Some((provider, source, observe, binding, root, body_control, consume, moved)) =
                closed_for
                && element == observe
                && let jump = self.named_range_loop_jump(body_control).or_else(|| {
                    self.named_range_loop_bare_return(body_control)
                        .map(crate::ownership_checking::NamedRangeLoopTransfer::Return)
                })
                && let [end] = &self.borrow_results.ends[first_end..]
                && end.binding() == binding
                && let Statement::Expression {
                    expression: observer,
                } = self.parsed.ast().statements().get(observe)?.payload()
            {
                let loop_exit = crate::ownership_checking::UnitDropPoint::LoopExit(
                    crate::type_checking::UnitStatementId::new(self.source_unit, provider),
                );
                self.borrow_results.named_range_loop_reuses.push(
                    crate::ownership_checking::borrow_result::NamedRangeLoopReuse {
                        loop_exit,
                        source: self.unit_expression(source),
                        body_control: self.unit_expression(body_control),
                        transfer: jump.map(|jump| {
                            use crate::ownership_checking::NamedRangeLoopTransfer::{
                                Break, Continue, Return,
                            };
                            match jump {
                                Break(id) => Break(self.unit_expression(id)),
                                Continue(id) => Continue(self.unit_expression(id)),
                                Return(id) => Return(self.unit_expression(id)),
                            }
                        }),
                        binding,
                        root,
                        observer: self.unit_expression(*observer),
                        end: end.point(),
                        consume: self.unit_expression(consume),
                        consumed_operand: self.unit_expression(moved),
                    },
                );
            }
            flows.merge(checked);
        }
        if self.diagnostics.len() == diagnostics_before_pair
            && let Some(pair) = pair.and_then(|site| site.finish(self, first_cut, &flows))
        {
            self.borrow_results.closed_range_pairs.push(pair);
        }
        Ok(flows)
    }
}
