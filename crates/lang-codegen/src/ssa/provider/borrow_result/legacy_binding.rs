use super::*;

impl UnitExpressionLowerer<'_> {
    pub(in crate::ssa) fn lower_result_binding(
        &mut self,
        symbol: UnitSymbolId,
        initializer: ExpressionId,
        span: Span,
    ) -> Result<LoweredValue, LoweringError> {
        let id = UnitExpressionId::new(self.source_unit, initializer);
        let fact = self
            .owned
            .borrow_results()
            .bindings()
            .iter()
            .find(|fact| fact.binding() == symbol && fact.initializer() == id)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        if fact.is_cursor() {
            // 游标只由所有权细化层归根（SPEC-1381）；按普通绑定处理会漏掉换绑。
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        // Only direct root Borrow parameter aliases remain here (SPEC-0393).
        let origin = match fact.origin() {
            UnitLoanTarget::Place(origin)
                if fact.storage() == BorrowBindingStorage::BorrowedStorage
                    && fact.source_loan().is_none()
                    && fact.parent().is_none()
                    && origin.is_root() =>
            {
                origin
            }
            _ => {
                // Preserve the legacy diagnostic for shapes that cannot lower on this route.
                validate_binding(
                    self.parsed,
                    self.names,
                    self.typed,
                    self.owned,
                    fact,
                    BindingControls {
                        independent_callbacks: &[],
                        allowed: None,
                        observer_loops: &Default::default(),
                        scope_indexes: None,
                    },
                )?;
                return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
            }
        };
        if self.direct_name_symbol(initializer, span)? != Some(origin.root()) {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        let Some(source) = self.borrow_bindings.get(&origin.root()).copied() else {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        };
        let ty = EntityType::Loan {
            kind: LoanKind::Shared,
            target: self.expression_ssa_type(initializer, span)?,
        };
        if self
            .function
            .entity(EntityId::Loan(source))
            .map(|data| data.ty)
            != Some(ty)
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        let (_, results) = self
            .function
            .append_instruction(
                self.block,
                Operation::SharedReborrow { source },
                vec![ty],
                Origin::Source(span),
            )
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        let EntityId::Loan(loan) = results[0] else {
            return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
        };
        self.borrow_bindings.insert(symbol, loan);
        Ok(LoweredValue::Unit)
    }

    pub(in crate::ssa) fn end_result_bindings(
        &mut self,
        point: UnitDropPoint,
    ) -> Result<(), LoweringError> {
        let ends = self
            .owned
            .borrow_results()
            .ends()
            .iter()
            .filter(|fact| fact.point() == point)
            .copied()
            .collect::<Vec<_>>();
        for fact in ends {
            let Some(loan) = self.borrow_bindings.remove(&fact.binding()) else {
                continue;
            };
            let span = self
                .function
                .entity(EntityId::Loan(loan))
                .ok_or_else(|| {
                    lowering_error(LoweringErrorKind::MissingFact, self.function.origin.span())
                })?
                .origin
                .span();
            self.function
                .append_instruction(
                    self.block,
                    Operation::BorrowEnd { loan },
                    Vec::new(),
                    Origin::Source(span),
                )
                .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        }
        Ok(())
    }
}
