//! Source-qualified static cursor formation/rebind via a single borrowed field-return
//! operand (SPEC-1491). The SSA verifier separately proves the actual callee.
use super::RefineInputs;
use lang_frontend::{
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{
        BorrowBindingStorage, BorrowRebindFact, BorrowSourceLoan, LoanKind, UnitLoanTarget,
    },
    parser::Expression,
    type_checking::{
        BorrowReturnOrigin, ExpressionCategory, NominalKind, ParameterMode, UnitCallTarget,
        UnitCallableTarget, UnitExpressionId, UnitTypeKind,
    },
};

impl RefineInputs<'_> {
    pub(super) fn cursor_projection_call(
        &self,
        fact: BorrowRebindFact<UnitExpressionId, UnitSymbolId>,
    ) -> Option<BorrowSourceLoan<UnitExpressionId>> {
        let source = fact.source_loan()?;
        let cursor = fact.binding();
        let call = source.call();
        let arg = source.argument();
        if cursor.source_unit() != self.source_unit
            || [fact.assignment(), fact.value(), call, arg]
                .iter()
                .any(|id| id.source_unit() != self.source_unit)
            || fact.value() != call
            || !self.substitutions.is_empty()
        {
            return None;
        }
        let ast = self.parsed.ast();
        let Expression::Assignment { target, value, .. } = ast
            .expressions()
            .get(fact.assignment().expression())
            .ok()?
            .payload()
        else {
            return None;
        };
        let target = ast.expressions().get(*target).ok()?;
        if *value != call.expression()
            || !matches!(target.payload(), Expression::Name)
            || self
                .references
                .get(&(target.span().start(), target.span().end()))
                != Some(&cursor)
        {
            return None;
        }
        let bindings = self.owned.borrow_results().bindings();
        let binding = &bindings[bindings
            .binary_search_by_key(&cursor, |row| row.binding())
            .ok()?];
        if !binding.is_cursor() || binding.storage() != BorrowBindingStorage::BorrowedStorage {
            return None;
        }
        self.exact_cursor_projection(binding, source, cursor, false)?;
        Some(source)
    }

    /// A direct static field result initializes a fresh cursor over one already
    /// formed, source-qualified local heap owner. No inherited or aliased root.
    pub(super) fn cursor_projection_initializer(
        &self,
        binding: &super::drop_index::BindingFact,
    ) -> Option<(UnitSymbolId, BorrowSourceLoan<UnitExpressionId>)> {
        let source = binding.source_loan()?;
        let cursor = binding.binding();
        let UnitLoanTarget::Place(place) = binding.origin() else {
            return None;
        };
        let root = place.root();
        if !binding.is_cursor()
            || binding.storage() != BorrowBindingStorage::BorrowedStorage
            || binding.parent().is_some()
            || binding.upstream_range_source().is_some()
            || !place.is_root()
            || cursor == root
            || [
                cursor.source_unit(),
                root.source_unit(),
                source.call().source_unit(),
                source.argument().source_unit(),
            ]
            .iter()
            .any(|unit| *unit != self.source_unit)
            || binding.initializer() != source.call()
            || !self.substitutions.is_empty()
            || self.receiver.is_some()
            || !self.parameters.is_empty()
            || self.static_self.is_some()
            || self.function_item.is_none()
            || binding.marker_span().source_id() != self.parsed.source_id()
            || self
                .owned
                .formed_owned_locals()
                .binary_search(&root)
                .is_err()
        {
            return None;
        }
        let declared = self
            .names
            .names()
            .source_units()
            .get(root.source_unit().index())?
            .resolution()
            .symbols()
            .get(root.symbol().index())?;
        if declared.id() != root.symbol()
            || declared.is_synthetic()
            || declared.kind() != SymbolKind::Variable
        {
            return None;
        }
        let root_ty = self.typed.symbol_type(root)?;
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self.typed.types().get(root_ty)?
        else {
            return None;
        };
        if !arguments.is_empty()
            || self
                .typed
                .signatures()
                .declaration(*declaration)?
                .nominal()?
                .kind()
                != NominalKind::Class
            || self.typed.expression_type(source.argument()) != Some(root_ty)
            || self
                .drop_index?
                .fresh_non_null_use(source.argument(), self.typed.non_null_uses())
                .is_some()
            || !matches!(self.typed.types().get(self.typed.symbol_type(cursor)?), Some(UnitTypeKind::Nullable(inner)) if *inner == root_ty)
        {
            return None;
        }
        let call = self.typed.call(source.call())?;
        if !matches!(call.arguments(), [mapping] if mapping.parameter_type() == root_ty) {
            return None;
        }
        self.exact_cursor_projection(binding, source, root, true)?;
        Some((root, source))
    }

    fn exact_cursor_projection(
        &self,
        binding: &super::drop_index::BindingFact,
        source: BorrowSourceLoan<UnitExpressionId>,
        operand_symbol: UnitSymbolId,
        initialization: bool,
    ) -> Option<()> {
        let cursor = binding.binding();
        let call = source.call();
        let arg = source.argument();
        let ast = self.parsed.ast();
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(call.expression()).ok()?.payload()
        else {
            return None;
        };
        let [operand] = arguments.as_slice() else {
            return None;
        };
        let node = ast.expressions().get(operand.value).ok()?;
        if operand.value != arg.expression()
            || operand.mode_marker.is_some()
            || operand.named_prefix.is_some()
            || !type_arguments.is_empty()
            || !matches!(node.payload(), Expression::Name)
            || self
                .references
                .get(&(node.span().start(), node.span().end()))
                != Some(&operand_symbol)
        {
            return None;
        }
        let descriptor = self.typed.call(call)?;
        let UnitCallTarget::Declaration(declaration) = descriptor.target() else {
            return None;
        };
        let [mapping] = descriptor.arguments() else {
            return None;
        };
        let contract = descriptor.borrow_return()?;
        if descriptor.expression() != call
            || descriptor.receiver().is_some()
            || descriptor.aborts()
            || contract.origin() != BorrowReturnOrigin::Parameter(0)
            || !descriptor.instance().type_arguments().is_empty()
            || mapping.argument_index() != 0
            || mapping.parameter_index() != 0
            || mapping.mode() != ParameterMode::Borrow
            || mapping.category() != ExpressionCategory::Place
            || mapping.crosses_thread()
            || self.typed.symbol_type(cursor) != Some(descriptor.return_type())
            || !self.owned.call_site_was_entered(call)
            || self.owned.call_may_dispatch(call) != Some(true)
            || !self.owned.call_argument_completed(arg)
        {
            return None;
        }
        let site = self.source_plan.call_site(self.source_token, call)?;
        let key = site.dispatch_key()?;
        if key.target() != UnitCallableTarget::Declaration(declaration)
            || key.is_specialized()
            || key.deinit_owner().is_some()
            || !site.delegation().is_empty()
        {
            return None;
        }
        let signature = self
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        let [formal] = signature.parameters() else {
            return None;
        };
        let declared_contract = signature.borrow_return()?;
        let formal_symbol = formal.symbol()?;
        let row = self
            .names
            .names()
            .index()
            .declarations()
            .get(declaration.index())?;
        if row.id() != declaration
            || row.source_unit() != formal_symbol.source_unit()
            || (initialization && row.source_unit() != self.source_unit)
            || signature.target() != UnitCallableTarget::Declaration(declaration)
            || signature.receiver().is_some()
            || !signature.type_parameters().is_empty()
            || signature.range_extension().is_some()
            || signature.trusted_extension().is_some()
            || formal.mode() != ParameterMode::Borrow
            || formal.ty() != mapping.parameter_type()
            || signature.return_type() != descriptor.return_type()
            || declared_contract.origin() != BorrowReturnOrigin::Parameter(0)
            || declared_contract.marker_span() != contract.marker_span()
        {
            return None;
        }
        let index = self.drop_index?;
        let planned = if initialization {
            self.source_plan.cursor_initializer_formal(declaration)
        } else {
            self.source_plan.cursor_projection_formal(declaration)
        };
        if planned != Some(formal_symbol) {
            return None;
        }
        let loans = self.owned.loans();
        let loan = index.exact_call_loan(call, arg, loans)?;
        if index.call_loan_count(call, loans) != 1
            || loan.kind() != LoanKind::Shared
            || loan.target() != binding.origin()
        {
            return None;
        }
        Some(())
    }
}

#[cfg(test)]
#[test]
fn cursor_initializer_index_refuses_actual_narrowed_argument_membership() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    let original = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/borrow_cursor_cli/call_initializer.ko.in"
    ));
    let source = original.replace(r#"println("read")"#, r#"println("${cur.value}")"#);
    let unit = UnitSource::analyze("cursor-init-membership.ko", &source).unwrap();
    unit.assert_frontend_clean();
    let [binding] = unit.ownership().borrow_results().bindings() else {
        panic!("one actual cursor binding");
    };
    let argument = binding.source_loan().unwrap().argument();
    let records = unit.types().non_null_uses();
    let narrowed = records
        .iter()
        .find(|row| row.symbol() == binding.binding())
        .expect("actual narrowed cursor read");
    let index = super::drop_index::RefineDropIndex::default();
    assert!(index.fresh_non_null_use(argument, records).is_none());
    assert_eq!(
        index.fresh_non_null_use(narrowed.expression(), records),
        Some(narrowed)
    );
    // The initializer gate uses presence, not unique authorization: even
    // duplicate matching uses must remain Some and therefore refuse.
    let duplicates = [*narrowed, *narrowed];
    let duplicate_index = super::drop_index::RefineDropIndex::default();
    assert_eq!(
        duplicate_index.fresh_non_null_use(narrowed.expression(), &duplicates),
        Some(narrowed)
    );
    assert!(
        duplicate_index
            .fresh_non_null_use(argument, &duplicates)
            .is_none()
    );
}
