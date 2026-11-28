//! CFG construction for the dedicated named route, with no UnitLoweringFacts.
use super::*;
use crate::ssa::{
    model::{ComparisonOperator, EntityId, LoanKind, ScalarConstant},
    refine::{RefineCallable, body::RStmt},
};
use lang_frontend::{
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, UnitLoanTarget},
    parser::{Item, LiteralKind, NameMarker},
    source::SourceMap,
    type_checking::{BuiltinType, CompilationUnitTypes, ContainerConstructionKind},
};

pub(in crate::ssa) struct NamedInputs<'a> {
    pub(in crate::ssa) sources: &'a SourceMap,
    pub(in crate::ssa) parsed: &'a lang_frontend::parser::ParsedFile,
    pub(in crate::ssa) typed: &'a CompilationUnitTypes,
    pub(in crate::ssa) source_unit: lang_frontend::name_resolution::SourceUnitId,
    pub(in crate::ssa) scope: StatementId,
    pub(in crate::ssa) span: Span,
    pub(in crate::ssa) parameters: &'a [UnitSymbolId],
    pub(in crate::ssa) declarations: &'a BTreeMap<(usize, usize), UnitSymbolId>,
    pub(in crate::ssa) references: &'a BTreeMap<(usize, usize), UnitSymbolId>,
    pub(in crate::ssa) callables: &'a BTreeMap<UnitExpressionId, RefineCallable>,
}
pub(super) struct NamedBuilder<'a> {
    pub(super) inputs: &'a NamedInputs<'a>,
    pub(super) types: &'a RefineTypes<'a>,
    pub(super) body: RefinedBody,
    pub(super) bindings: BTreeMap<UnitSymbolId, Slot>,
    pub(super) borrowed: BTreeMap<UnitSymbolId, Slot>,
    pub(super) temporaries: BTreeMap<UnitExpressionId, Slot>,
    block: Option<BlockRef>,
}

impl<'a> NamedBuilder<'a> {
    pub(super) fn new(inputs: &'a NamedInputs<'a>, types: &'a RefineTypes<'a>) -> Self {
        let mut body = RefinedBody::default();
        let entry = body.block();
        Self {
            inputs,
            types,
            body,
            block: Some(entry),
            bindings: BTreeMap::new(),
            borrowed: BTreeMap::new(),
            temporaries: BTreeMap::new(),
        }
    }

    pub(super) fn current(&self, at: Span) -> Result<BlockRef, LoweringError> {
        self.block
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, at))
    }

    pub(super) fn node(
        &self,
        expression: ExpressionId,
    ) -> Result<(Expression, Span), LoweringError> {
        self.inputs
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .map(|node| (node.payload().clone(), node.span()))
            .map_err(|_| error(LoweringErrorKind::MissingFact, self.inputs.span))
    }

    pub(super) fn ssa_type(&self, ty: UnitTypeId, at: Span) -> Result<SsaTypeId, LoweringError> {
        self.types
            .type_ids
            .get(&ty)
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, at))
    }

    pub(super) fn is_unit(&self, ty: UnitTypeId) -> bool {
        self.inputs.typed.types().get(ty) == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
    }

    pub(super) fn enter(&mut self, block: BlockRef) {
        self.block = Some(block);
    }

    pub(super) fn terminate(&mut self, term: RTerm, at: Span) -> Result<(), LoweringError> {
        let block = self.current(at)?;
        if self.body.blocks[block.0].terminator.is_some() {
            return Err(error(LoweringErrorKind::InvalidModel, at));
        }
        for successor in term.successors() {
            self.body.blocks[successor.0].has_predecessor = true;
        }
        self.body.blocks[block.0].terminator = Some((term, at));
        self.block = None;
        Ok(())
    }

    pub(super) fn goto(&mut self, target: BlockRef, at: Span) -> Result<(), LoweringError> {
        self.terminate(RTerm::Goto(target), at)
    }

    pub(super) fn push(
        &mut self,
        op: ROp,
        results: Vec<Slot>,
        at: Span,
    ) -> Result<(), LoweringError> {
        let block = self.current(at)?;
        if self.body.blocks[block.0].terminator.is_some() {
            return Err(error(LoweringErrorKind::InvalidModel, at));
        }
        self.body.blocks[block.0].statements.push(RStmt {
            op,
            results,
            span: at,
            loan_tag: None,
            fresh_loop_tag: None,
            loop_tag: None,
        });
        Ok(())
    }

    pub(super) fn value(
        &mut self,
        op: ROp,
        ty: EntityType,
        at: Span,
    ) -> Result<Slot, LoweringError> {
        let slot = self.body.slot(ty);
        self.push(op, vec![slot], at)?;
        Ok(slot)
    }

    pub(super) fn named_container_symbol(
        &self,
        expression: ExpressionId,
        at: Span,
    ) -> Result<UnitSymbolId, LoweringError> {
        let (node, span) = self.node(expression)?;
        if !matches!(node, Expression::Name) {
            return Err(error(LoweringErrorKind::MissingFact, at));
        }
        self.inputs
            .references
            .get(&(span.start(), span.end()))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, at))
    }

    pub(super) fn bind_parameters(&mut self, entities: &[EntityId]) -> Result<(), LoweringError> {
        let [EntityId::Loan(_), EntityId::Loan(_)] = entities else {
            return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
        };
        let [a, b] = self.inputs.parameters else {
            return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
        };
        for symbol in [*a, *b] {
            let ty = self
                .inputs
                .typed
                .symbol_type(symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, self.inputs.span))?;
            let target = self.ssa_type(ty, self.inputs.span)?;
            let slot = self.body.slot(EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            });
            self.body.parameters.push(slot);
            if self.borrowed.insert(symbol, slot).is_some() {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
        }
        Ok(())
    }

    pub(super) fn prelude(
        &mut self,
        plan: &UnitRotationBody,
        [root, first, prior]: [StatementId; 3],
    ) -> Result<(), LoweringError> {
        let at = self.inputs.span;
        let missing = || error(LoweringErrorKind::MissingFact, at);
        let [current, earlier, backing] = plan.bindings();
        let initializer = |stmt, binding| {
            let ast = self.inputs.parsed.ast();
            let statement = ast.statements().get(stmt).ok()?;
            let Statement::LocalVariable { declaration } = statement.payload() else {
                return None;
            };
            let Item::Variable {
                name: NameMarker::Present(name),
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            let symbol = self
                .inputs
                .declarations
                .get(&(name.start(), name.end()))
                .copied();
            (symbol == Some(binding)).then_some(*initializer)
        };
        let init = initializer(root, backing).ok_or_else(missing)?;
        let qualified = UnitExpressionId::new(self.inputs.source_unit, init);
        let [first_formal, next_formal] = self.inputs.parameters else {
            return Err(missing());
        };
        if qualified != plan.scope().1
            || plan.providers().map(|p| match p.source() {
                Some(UnitLoanTarget::Place(place)) if place.is_root() => Some(place.root()),
                _ => None,
            }) != [Some(*first_formal), Some(*next_formal)]
        {
            return Err(missing());
        }
        let desc = self
            .inputs
            .typed
            .container_construction(qualified)
            .ok_or_else(missing)?;
        let (Expression::Call { arguments, .. }, constructor_span) = self.node(init)? else {
            return Err(missing());
        };
        if desc.kind() != ContainerConstructionKind::ListForm
            || self.inputs.typed.symbol_type(backing) != Some(desc.container_type())
            || self.inputs.typed.types().get(desc.element_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        {
            return Err(missing());
        }
        let int = self.ssa_type(desc.element_type(), constructor_span)?;
        let container = self.ssa_type(desc.container_type(), constructor_span)?;
        let mut elements = Vec::new();
        for arg in arguments {
            let (Expression::Literal(LiteralKind::Integer(kind)), at) = self.node(arg.value)?
            else {
                return Err(missing());
            };
            let arg_id = UnitExpressionId::new(self.inputs.source_unit, arg.value);
            if self.inputs.typed.expression_type(arg_id) != Some(desc.element_type()) {
                return Err(missing());
            }
            let text = self.inputs.sources.slice(at).map_err(|_| missing())?;
            let value = lang_frontend::type_checking::integer_literal_magnitude(text, kind)
                .and_then(|value| i128::try_from(value).ok())
                .ok_or_else(missing)?;
            elements.push(self.value(
                ROp::Constant(ScalarConstant::Integer(value)),
                EntityType::Value(int),
                at,
            )?);
        }
        let owner = self.value(
            ROp::ContainerConstruct {
                container,
                elements,
            },
            EntityType::Value(container),
            constructor_span,
        )?;
        self.bindings.insert(backing, owner);

        for (statement, binding) in [(first, current), (prior, earlier)] {
            let lambda = initializer(statement, binding).ok_or_else(missing)?;
            let span = self.node(lambda)?.1;
            let id = UnitExpressionId::new(self.inputs.source_unit, lambda);
            let callable = self
                .inputs
                .callables
                .get(&id)
                .cloned()
                .ok_or_else(missing)?;
            if !callable.captures.is_empty() {
                return Err(missing());
            }
            let slot = self.form_declared_callable(lambda, &callable, span)?;
            if self.temporaries.remove(&id) != Some(slot) {
                return Err(missing());
            }
            self.bindings.insert(binding, slot);
        }
        Ok(())
    }

    pub(super) fn form_callable(
        &mut self,
        lambda: ExpressionId,
        at: Span,
    ) -> Result<Slot, LoweringError> {
        let id = UnitExpressionId::new(self.inputs.source_unit, lambda);
        let plan = self
            .inputs
            .callables
            .get(&id)
            .cloned()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, at))?;
        self.form_declared_callable(lambda, &plan, at)
    }

    pub(super) fn form_declared_callable(
        &mut self,
        lambda: ExpressionId,
        plan: &RefineCallable,
        at: Span,
    ) -> Result<Slot, LoweringError> {
        self.form_declared_callable_with_copy(lambda, plan, at, None)
    }

    // Only the exact private nested route can nominate one checked scalar Copy field.
    pub(super) fn form_declared_callable_with_copy(
        &mut self,
        lambda: ExpressionId,
        plan: &RefineCallable,
        at: Span,
        copy: Option<UnitSymbolId>,
    ) -> Result<Slot, LoweringError> {
        let mut captures = Vec::new();
        for field in &plan.captures {
            let missing = || error(LoweringErrorKind::MissingFact, at);
            let owner = *self.bindings.get(&field.symbol).ok_or_else(missing)?;
            if self.body.slots[owner.0] != EntityType::Value(field.ty)
                || field.captured_view.is_some()
            {
                return Err(missing());
            }
            let operand = match (field.mode, field.effect) {
                (ClosureCaptureMode::Owned, ClosureCaptureEffect::Copy)
                    if copy == Some(field.symbol) =>
                {
                    super::super::callable::copy_capture_operand(
                        None,
                        Some(owner),
                        field.ty,
                        at,
                        |op, ty, span| self.value(op, ty, span),
                    )?
                }
                (ClosureCaptureMode::Owned, ClosureCaptureEffect::Move) => {
                    self.bindings.remove(&field.symbol);
                    owner
                }
                (ClosureCaptureMode::Shared, ClosureCaptureEffect::Borrow) => {
                    let place =
                        self.value(ROp::RootPlace { owner }, EntityType::Place(field.ty), at)?;
                    self.value(
                        ROp::BorrowBegin {
                            place,
                            kind: LoanKind::Shared,
                        },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: field.ty,
                        },
                        at,
                    )?
                }
                _ => return Err(missing()),
            };
            captures.push(operand);
        }
        let op = if captures.is_empty() {
            ROp::FunctionAddress { target: plan.thunk }
        } else {
            ROp::ClosureConstruct {
                closure: plan.callable,
                thunk: plan.thunk,
                captures,
            }
        };
        let slot = self.value(op, EntityType::Value(plan.callable), at)?;
        if self
            .temporaries
            .insert(UnitExpressionId::new(self.inputs.source_unit, lambda), slot)
            .is_some()
        {
            return Err(error(LoweringErrorKind::InvalidModel, at));
        }
        Ok(slot)
    }

    pub(super) fn guard_list_delivery_edge(
        &mut self,
        cursor: Slot,
        length: Slot,
        boolean: UnitTypeId,
        [header, successor, exhausted]: [BlockRef; 3],
        at: Span,
    ) -> Result<(), LoweringError> {
        self.enter(header);
        let condition = self.value(
            ROp::Compare {
                operator: ComparisonOperator::LessThan,
                left: cursor,
                right: length,
            },
            EntityType::Value(self.ssa_type(boolean, at)?),
            at,
        )?;
        self.terminate(
            RTerm::Branch {
                condition,
                when_true: successor,
                when_false: exhausted,
            },
            at,
        )
    }

    pub(super) fn deliver_shared_sequential_element(
        &mut self,
        source: Slot,
        cursor: Slot,
        element_ty: SsaTypeId,
        loan_type: EntityType,
        _: bool,
        at: Span,
    ) -> Result<Slot, LoweringError> {
        let place = self.value(
            ROp::ContainerElementPlace {
                owner: source,
                index: cursor,
            },
            EntityType::Place(element_ty),
            at,
        )?;
        self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            loan_type,
            at,
        )
    }
}
