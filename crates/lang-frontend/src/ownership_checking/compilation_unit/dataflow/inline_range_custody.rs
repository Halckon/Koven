//! An immediately consumed Range can inherit the actual loan of an inline Borrow producer.
use super::*;
use crate::{
    ownership_checking::{BorrowSourceLoan, UnitLoanTarget},
    parser::{Expression, LiteralKind},
    type_checking::{
        BorrowReturnOrigin, BuiltinType, CallableResultSource, IntrinsicTypeConstructor,
        ParameterMode, UnitCallTarget, UnitTypeKind,
    },
};

pub(super) struct Scope {
    pub(super) carrier: ExpressionId,
    pub(super) consumer: ExpressionId,
    pub(super) producer: ExpressionId,
    pub(super) loan: Option<Upstream>,
}

pub(super) struct Upstream {
    pub(super) source: BorrowSourceLoan<UnitExpressionId>,
    pub(super) target: UnitLoanTarget,
    pub(super) begin: Span,
}

impl Checker<'_> {
    pub(super) fn inline_range_scope(
        &self,
        consumer: ExpressionId,
        argument: ExpressionId,
        carrier: ExpressionId,
    ) -> Option<Scope> {
        let ast = self.parsed.ast();
        let call = |id| self.typed.call(self.unit_expression(id));
        let outer = call(consumer)?;
        if outer.aborts()
            || outer.receiver().is_some()
            || !matches!(outer.target(), UnitCallTarget::Declaration(_))
            || outer.result_source() != CallableResultSource::Owned
            || self.typed.types().get(outer.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || !matches!(outer.arguments(), [arg] if arg.mode() == ParameterMode::Borrow && !arg.crosses_thread())
            || argument != carrier
            || !self.borrow_call_shape_allows(consumer, argument)
        {
            return None;
        }
        let range = call(carrier)?.range_construction()?;
        if ![range.begin(), range.end()].into_iter().all(|id| {
            matches!(
                ast.expressions()
                    .get(id.expression())
                    .map(|node| node.payload()),
                Ok(Expression::Literal(LiteralKind::Integer(_)))
            )
        }) {
            return None;
        }
        let producer = range.source().expression();
        let inner = call(producer)?;
        if inner.aborts()
            || inner.receiver().is_some()
            || !matches!(inner.target(), UnitCallTarget::Declaration(_))
            || inner.borrow_return()?.origin() != BorrowReturnOrigin::Parameter(0)
            || !matches!(inner.arguments(), [arg] if arg.mode() == ParameterMode::Borrow && !arg.crosses_thread())
        {
            return None;
        }
        let source = self.borrowed_call_source(producer)?;
        let place = self.place(source).ok()??;
        let source_ty = self.typed.expression_type(self.unit_expression(source))?;
        if !place.is_root()
            || !self.formed_owned_locals.contains(&place.root())
            || source_ty != inner.return_type()
            || !matches!(
                self.typed.types().get(source_ty),
                Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::List,
                    ..
                })
            )
            || !matches!(
                ast.expressions().get(source).ok()?.payload(),
                Expression::Name
            )
        {
            return None;
        }
        Some(Scope {
            carrier,
            consumer,
            producer,
            loan: None,
        })
    }

    pub(super) fn inline_range_argument(&self, call: ExpressionId, argument: ExpressionId) -> bool {
        self.inline_range.as_ref().is_some_and(|scope| {
            scope.carrier == call && scope.producer == argument && scope.loan.is_none()
        })
    }

    pub(super) fn record_inline_range_source(
        &mut self,
        carrier: ExpressionId,
        producer: ExpressionId,
        flows: &mut Flows,
    ) -> Result<(), OwnershipCheckingError> {
        let Some(next) = flows.next.as_mut() else {
            return Ok(());
        };
        let call = self.unit_expression(producer);
        let carrier_call = self.unit_expression(carrier);
        let candidate = self.borrowed_call_source(producer).and_then(|arg| {
            let argument = self.unit_expression(arg);
            let mut rows = self.loans.iter().filter(|fact| {
                fact.call() == call
                    && fact.argument() == argument
                    && fact.kind() == LoanKind::Shared
            });
            let fact = rows.next()?;
            if rows.next().is_some() {
                return None;
            }
            let UnitLoanTarget::Place(place) = fact.target() else {
                return None;
            };
            let target = ActiveLoanTarget::Place(place.clone());
            let origin = fact.begin_span();
            let mut active = next.loans.iter_mut().filter(|loan| {
                loan.owner == ActiveLoanOwner::Call(call)
                    && loan.origin == origin
                    && loan.target == target
                    && loan.kind == LoanKind::Shared
                    && !loan.reserved
            });
            let loan = active.next()?;
            if active.next().is_some() {
                return None;
            }
            loan.owner = ActiveLoanOwner::Call(carrier_call);
            Some(Upstream {
                source: BorrowSourceLoan { call, argument },
                target: fact.target().clone(),
                begin: origin,
            })
        });
        if let Some(upstream) = candidate {
            if let Some(scope) = &mut self.inline_range {
                scope.loan = Some(upstream);
            }
            return Ok(());
        }
        self.emit_borrow_binding_diagnostic(
            codes::UNSUPPORTED_BORROW_FLOW,
            "inline range cannot identify its actual incoming borrow loan",
            self.parsed.ast().expressions().get(producer)?.span(),
        )
    }

    pub(super) fn inline_range_loan(&self, carrier: ExpressionId) -> Option<&Upstream> {
        let scope = self
            .inline_range
            .as_ref()
            .filter(|scope| scope.carrier == carrier)?;
        scope.loan.as_ref()
    }
}
