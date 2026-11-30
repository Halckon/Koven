//! One lazy, source-qualified construction index for checked local carriers.
use super::{Checker, UnitExpressionId, UnitTypeId};
use crate::type_checking::{
    ContainerConstructionKind, SequentialContainerKind, UnitAssignmentDescriptor,
};
use std::{cell::OnceCell, collections::BTreeMap};

type ListFormTypes = (UnitTypeId, UnitTypeId);
type Forms = BTreeMap<UnitExpressionId, Option<ListFormTypes>>;

#[derive(Default)]
pub(super) struct ListForms {
    forms: OnceCell<Forms>,
    break_assignments: OnceCell<BTreeMap<UnitExpressionId, Option<UnitAssignmentDescriptor>>>,
}

impl Checker<'_> {
    pub(super) fn indexed_list_forms(&self) -> Option<&Forms> {
        Some(self.list_forms?.forms.get_or_init(|| {
            let mut rows = BTreeMap::new();
            for descriptor in self.typed.container_constructions() {
                if descriptor.kind() == ContainerConstructionKind::ListForm
                    && descriptor.container() == SequentialContainerKind::List
                {
                    rows.entry(descriptor.expression())
                        .and_modify(|prior| *prior = None)
                        .or_insert(Some((
                            descriptor.container_type(),
                            descriptor.element_type(),
                        )));
                }
            }
            rows
        }))
    }

    /// Narrow mixed-Break admission requires a unique checked assignment.
    /// Populate once per Unit, and only after the rest of a candidate matched.
    pub(super) fn indexed_break_assignment(
        &self,
        expression: UnitExpressionId,
    ) -> Option<UnitAssignmentDescriptor> {
        self.list_forms?
            .break_assignments
            .get_or_init(|| {
                let mut rows = BTreeMap::new();
                for descriptor in self.typed.assignments().iter().copied() {
                    rows.entry(descriptor.expression())
                        .and_modify(|previous| *previous = None)
                        .or_insert(Some(descriptor));
                }
                rows
            })
            .get(&expression)
            .copied()
            .flatten()
    }
}
