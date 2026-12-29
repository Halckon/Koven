//! Source-qualified indices for immediate factory proof, built once per Unit.
use super::{HashMap, HashSet, RefineDropIndex, SourceId, SourceUnitId, UnitExpressionId};
use lang_frontend::ownership_checking::{
    UnitClosureCaptureDescriptor, UnitDropFact, UnitDropTarget, UnitReceiverOwnershipFact,
    UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
};

pub(super) type Rows = HashMap<UnitExpressionId, Vec<usize>>;
pub(super) type ReceiverRows = HashMap<UnitExpressionId, Option<usize>>;
pub(super) type Initializers = HashMap<(SourceUnitId, SourceId), HashSet<UnitExpressionId>>;

impl RefineDropIndex {
    // Once per physical/source-qualified file. A nested invocation never
    // inherits the surrounding immutable local's initializer identity.
    pub(in crate::ssa::refine) fn is_factory_initializer(
        &self,
        expression: UnitExpressionId,
        parsed: &lang_frontend::parser::ParsedFile,
    ) -> bool {
        use lang_frontend::parser::{Item, Statement, VariableKind};
        self.factory_initializers
            .borrow_mut()
            .entry((expression.source_unit(), parsed.source_id()))
            .or_insert_with(|| {
                let ast = parsed.ast();
                ast.statements()
                    .iter()
                    .filter_map(|(_, row)| {
                        let Statement::LocalVariable { declaration } = row.payload() else {
                            return None;
                        };
                        let Item::Variable {
                            kind: VariableKind::Val,
                            initializer,
                            ..
                        } = ast.items().get(*declaration).ok()?.payload()
                        else {
                            return None;
                        };
                        Some(UnitExpressionId::new(
                            expression.source_unit(),
                            *initializer,
                        ))
                    })
                    .collect()
            })
            .contains(&expression)
    }

    pub(in crate::ssa::refine) fn factory_temporary_rows(
        &self,
        owner: UnitExpressionId,
        facts: &[UnitDropFact],
    ) -> &[usize] {
        self.factory_temporary_drops
            .get_or_init(|| {
                let mut rows = Rows::new();
                for (ordinal, fact) in facts.iter().enumerate() {
                    if let UnitDropTarget::Temporary(owner) = fact.target() {
                        rows.entry(owner).or_default().push(ordinal);
                    }
                }
                rows
            })
            .get(&owner)
            .map_or(&[], Vec::as_slice)
    }

    /// A closed display call owns exactly this one ordinary parent cleanup.
    /// Reuse the Unit-local target and emission indexes; conflicting duplicate
    /// retirements or another row at this point cannot authorize the new route.
    pub(in crate::ssa) fn exact_display_parent_drop(
        &self,
        facts: &[UnitDropFact],
        parent: UnitExpressionId,
        call: UnitExpressionId,
        origin: lang_frontend::source::Span,
    ) -> bool {
        use lang_frontend::ownership_checking::UnitDropPoint;
        let point = UnitDropPoint::CallReturn(call);
        let [ordinal] = self.factory_temporary_rows(parent, facts) else {
            return false;
        };
        parent.source_unit() == call.source_unit()
            && self.emission_rows(point, facts) == [*ordinal]
            && facts.get(*ordinal).is_some_and(|row| {
                row.target() == UnitDropTarget::Temporary(parent)
                    && row.point() == point
                    && row.value_origin() == origin
                    && !row.is_conditional_temporary()
            })
    }

    /// Ordinary Display borrows a receiver, not an explicit call operand.
    /// Its real FE row names the field expression and the enclosing temporary
    /// parent. Index once per Unit and fail closed on any duplicate call row.
    pub(in crate::ssa) fn exact_display_parent_receiver(
        &self,
        facts: &[UnitReceiverOwnershipFact],
        call: UnitExpressionId,
        operand: UnitExpressionId,
        parent: UnitExpressionId,
        ty: lang_frontend::type_checking::UnitTypeId,
        spans: (lang_frontend::source::Span, lang_frontend::source::Span),
    ) -> bool {
        use lang_frontend::type_checking::UnitCallReceiverOrigin;
        let rows = self.factory_display_receivers.get_or_init(|| {
            let mut rows = ReceiverRows::new();
            for (ordinal, fact) in facts.iter().enumerate() {
                rows.entry(fact.call())
                    .and_modify(|previous| *previous = None)
                    .or_insert(Some(ordinal));
            }
            rows
        });
        let Some(Some(ordinal)) = rows.get(&call) else {
            return false;
        };
        let (begin, end) = spans;
        call.source_unit() == operand.source_unit()
            && call.source_unit() == parent.source_unit()
            && facts.get(*ordinal).is_some_and(|row| {
                row.call() == call
                    && row.source() == UnitCallReceiverOrigin::Expression(operand)
                    && row.target() == &UnitReceiverOwnershipTarget::Temporary(parent)
                    && row.kind() == UnitReceiverOwnershipKind::SharedLoan
                    && row.receiver_type() == ty
                    && row.begin_span() == begin
                    && row.end_span() == end
                    && !row.is_receiver_reservation()
                    && row.activation_point().is_none()
            })
    }

    /// The exact factory-display path may fall back only if its selected
    /// CallReturn row is absent. A selected row with contradictory additional
    /// cleanup or origin evidence is a refusal, never a legacy admission.
    pub(in crate::ssa) fn selected_display_parent_drop(
        &self,
        facts: &[UnitDropFact],
        parent: UnitExpressionId,
        call: UnitExpressionId,
        origin: lang_frontend::source::Span,
    ) -> Option<bool> {
        use lang_frontend::ownership_checking::UnitDropPoint;
        self.factory_temporary_rows(parent, facts)
            .iter()
            .any(|ordinal| {
                facts
                    .get(*ordinal)
                    .is_some_and(|row| row.point() == UnitDropPoint::CallReturn(call))
            })
            .then(|| self.exact_display_parent_drop(facts, parent, call, origin))
    }

    pub(in crate::ssa::refine) fn factory_capture_rows(
        &self,
        lambda: UnitExpressionId,
        facts: &[UnitClosureCaptureDescriptor],
    ) -> &[usize] {
        self.factory_capture_rows
            .get_or_init(|| {
                let mut rows = Rows::new();
                for (ordinal, capture) in facts.iter().enumerate() {
                    rows.entry(capture.lambda()).or_default().push(ordinal);
                }
                rows
            })
            .get(&lambda)
            .map_or(&[], Vec::as_slice)
    }
}
