//! One lazy, source-qualified construction index for checked local carriers.
use super::{Checker, UnitExpressionId, UnitTypeId};
use crate::type_checking::{ContainerConstructionKind, SequentialContainerKind};
use std::{cell::OnceCell, collections::BTreeMap};

type ListFormTypes = (UnitTypeId, UnitTypeId);
type Forms = BTreeMap<UnitExpressionId, Option<ListFormTypes>>;

pub(super) type ListForms = OnceCell<Forms>;

impl Checker<'_> {
    pub(super) fn indexed_list_forms(&self) -> Option<&Forms> {
        Some(self.list_forms?.get_or_init(|| {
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
}
