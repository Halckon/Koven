//! One ordinary normal-return print of a field borrowed from a live Map slot.
//! The canonical source lease remains the Map field, not the payload field.
use super::{Action, DropPlanner, ValueState};
use crate::{
    name_resolution::SymbolKind,
    ownership_checking::{BorrowBindingStorage, LoanKind, UnitLoanFact, UnitLoanTarget},
    parser::Expression,
    type_checking::{
        ExpressionCategory, IntrinsicTypeConstructor, NominalKind, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitTypeId, UnitTypeKind,
    },
};

impl DropPlanner<'_, '_> {
    pub(super) fn observes_projected_map_print(
        &self,
        loan: &UnitLoanFact,
        state: &ValueState,
    ) -> bool {
        self.projected_map_print_evidence(loan, state).is_some()
    }

    fn projected_map_print_evidence(&self, loan: &UnitLoanFact, state: &ValueState) -> Option<()> {
        // Reuse the trusted unary synchronous String println contract, never
        // qualify an unwind or a general external/escaping call.
        let string = self.trusted_string_print(loan)?;
        if !self.loop_boundaries.is_empty()
            || !state.iterations.is_empty()
            || state.lambda.is_some()
            || !state.pending_borrow_results.is_empty()
            || !state.pending_temporaries.is_empty()
        {
            return None;
        }
        let [super::super::model::PendingLoan(Action::EndCallLoan(pending), 0, _)] =
            state.pending_loans.as_slice()
        else {
            return None;
        };
        if pending != loan {
            return None;
        }
        let checker = self.checker;
        let typed = checker.typed;
        let ast = checker.parsed.ast();
        let argument = loan.argument();
        let projection = typed.aggregate_projection(argument)?;
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        let parent_node = ast.expressions().get(receiver.expression()).ok()?;
        if projection.expression() != argument
            || projection.kind() != UnitAggregateProjectionKind::Field
            || receiver.source_unit() != checker.source_unit
            || !matches!(parent_node.payload(), Expression::Name)
            || projection.ty() != string
            || typed.expression_category(argument) != Some(ExpressionCategory::Place)
        {
            return None;
        }
        let parent = checker.reference_symbol(parent_node.span())?;
        let parent_place = checker.place(receiver.expression()).ok()??;
        let member_place = checker.place(argument.expression()).ok()??;
        if parent.source_unit() != checker.source_unit
            || checker.symbol_kind(parent) != Some(SymbolKind::Variable)
            || !parent_place.is_root()
            || parent_place.root() != parent
            || member_place.root() != parent
            || member_place.as_field_path() != Some(&[projection.field()][..])
            || state.borrow_bindings.as_slice() != [parent]
        {
            return None;
        }
        let binding = self.unique_borrow_binding_by_symbol(parent)?;
        let source = binding.source_loan()?;
        let parent_ty = typed.symbol_type(parent)?;
        if binding.storage() != BorrowBindingStorage::BorrowedStorage
            || binding.parent().is_some()
            || binding.origin() != loan.target()
            || binding.initializer() != source.call()
            || source.call().source_unit() != checker.source_unit
            || source.argument().source_unit() != checker.source_unit
            || typed.expression_type(receiver) != Some(parent_ty)
            || !self.concrete_print_field(
                parent_ty,
                NominalKind::ValueClass,
                projection.field(),
                string,
            )
        {
            return None;
        }

        let map = typed.map_require_value(source.call())?;
        if map.expression() != source.call()
            || map.receiver() != source.argument()
            || map.value_type() != parent_ty
        {
            return None;
        }
        let UnitLoanTarget::Place(origin) = binding.origin() else {
            return None;
        };
        let [map_field] = origin.as_field_path()? else {
            return None;
        };
        let owner = origin.root();
        if owner.source_unit() != checker.source_unit
            || !self.is_observable_owned_loan_root(owner)
            || !self.loan_provenance().formed_owned.contains(&owner)
            || state.position(owner).is_none()
            || checker.place(source.argument().expression()).ok()?? != *origin
        {
            return None;
        }
        let map_projection = typed.aggregate_projection(source.argument())?;
        let UnitAggregateProjectionReceiver::Expression(base) = map_projection.receiver() else {
            return None;
        };
        let base_node = ast.expressions().get(base.expression()).ok()?;
        let map_ty = typed.expression_type(source.argument())?;
        let owner_ty = typed.symbol_type(owner)?;
        let Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap,
            arguments,
        }) = typed.types().get(map_ty)
        else {
            return None;
        };
        if map_projection.expression() != source.argument()
            || map_projection.kind() != UnitAggregateProjectionKind::Field
            || map_projection.field() != *map_field
            || map_projection.ty() != map_ty
            || arguments.as_slice() != [map.key_type(), parent_ty]
            || base.source_unit() != checker.source_unit
            || !matches!(base_node.payload(), Expression::Name)
            || checker.reference_symbol(base_node.span()) != Some(owner)
            || typed.expression_type(base) != Some(owner_ty)
            || !self.concrete_print_field(owner_ty, NominalKind::Class, *map_field, map_ty)
        {
            return None;
        }
        // Registrations are indexed from actual checker rows and preserve
        // duplicates. No synthetic parent or child loan/end is constructed here.
        let registrations = self.pending_loan_registrations.get()?;
        let [source_loan] = registrations
            .get(&(source.call(), source.argument()))?
            .as_slice()
        else {
            return None;
        };
        let [current] = registrations.get(&(loan.call(), argument))?.as_slice() else {
            return None;
        };
        if source_loan.kind() != LoanKind::Shared
            || source_loan.target() != binding.origin()
            || *current != loan
        {
            return None;
        }
        // The caller retires the exact pending call token, not its inherited
        // source or the established lexical parent binding.
        Some(())
    }

    fn concrete_print_field(
        &self,
        owner: UnitTypeId,
        kind: NominalKind,
        field: crate::name_resolution::UnitSymbolId,
        field_ty: UnitTypeId,
    ) -> bool {
        let typed = self.checker.typed;
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = typed.types().get(owner)
        else {
            return false;
        };
        arguments.is_empty()
            && typed
                .signatures()
                .declaration(*declaration)
                .and_then(|record| record.nominal())
                .is_some_and(|nominal| {
                    nominal.kind() == kind
                        && nominal.type_parameters().is_empty()
                        && nominal.fields().iter().any(|candidate| {
                            candidate.symbol() == field && candidate.ty() == field_ty
                        })
                })
    }
}
