use std::collections::BTreeMap;

use super::BuiltinType;

pub(crate) trait CanonicalTypeId: Copy {
    fn from_index(index: usize) -> Self;
    fn index(self) -> usize;
}

pub(crate) trait CanonicalTypeKind: Clone + Ord {
    type Id: CanonicalTypeId;

    fn initial_kinds() -> Vec<Self>;
    fn builtin(builtin: BuiltinType) -> Self;
}

/// 公共 local/unit 类型表共同使用的插入有序结构去重核心。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CanonicalTypeTable<K>
where
    K: CanonicalTypeKind,
{
    kinds: Vec<K>,
    ids: BTreeMap<K, K::Id>,
}

impl<K> CanonicalTypeTable<K>
where
    K: CanonicalTypeKind,
{
    pub(crate) fn new() -> Self {
        let mut table = Self {
            kinds: Vec::new(),
            ids: BTreeMap::new(),
        };
        for kind in K::initial_kinds() {
            table.intern(kind);
        }
        table
    }

    pub(crate) fn intern(&mut self, kind: K) -> K::Id {
        match super::canonical_kernel::plan_intern_slot(
            self.ids.get(&kind).copied().map(CanonicalTypeId::index),
            self.kinds.len(),
        ) {
            super::canonical_kernel::InternSlot::Existing(index) => K::Id::from_index(index),
            super::canonical_kernel::InternSlot::Append(index) => {
                let id = K::Id::from_index(index);
                self.kinds.push(kind.clone());
                self.ids.insert(kind, id);
                id
            }
        }
    }

    pub(crate) fn get(&self, id: K::Id) -> Option<&K> {
        let index = super::canonical_kernel::valid_entry_index(id.index(), self.kinds.len())?;
        self.kinds.get(index)
    }

    pub(crate) fn builtin(&self, builtin: BuiltinType) -> Option<K::Id> {
        self.ids.get(&K::builtin(builtin)).copied()
    }

    pub(crate) fn find(&self, kind: &K) -> Option<K::Id> {
        self.ids.get(kind).copied()
    }

    pub(crate) fn kinds(&self) -> impl Iterator<Item = &K> {
        self.kinds.iter()
    }

    pub(crate) fn len(&self) -> usize {
        self.kinds.len()
    }

    /// Discard a speculative suffix whose IDs have not escaped the caller.
    pub(super) fn discard_after(&mut self, checkpoint: usize) {
        let (retained, _removed) =
            super::canonical_kernel::suffix_split_counts(self.kinds.len(), checkpoint)
                .expect("checkpoint must not exceed canonical table length");
        for kind in self.kinds.drain(retained..) {
            self.ids.remove(&kind);
        }
    }

    /// Detach a private suffix for later selective replay.
    pub(super) fn take_after(&mut self, checkpoint: usize) -> Vec<K> {
        let (retained, _removed) =
            super::canonical_kernel::suffix_split_counts(self.kinds.len(), checkpoint)
                .expect("checkpoint must not exceed canonical table length");
        let suffix = self.kinds.split_off(retained);
        for kind in &suffix {
            self.ids.remove(kind);
        }
        suffix
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        BuiltinType, IntegerConstraint, TypeId, TypeKind, TypeTable,
        compilation_unit::{UnitTypeId, UnitTypeKind, UnitTypeTable},
    };

    #[test]
    fn local_and_unit_seed_kinds_have_the_same_exact_tail_order() {
        let local = TypeTable::new();
        let unit = UnitTypeTable::new();
        // 保留已退休 integration Single checker 消费者的完整 builtin 身份对照。
        // 这里直接检查仍在使用的两种表，不重新运行旧检查管线。
        for builtin in BuiltinType::ALL {
            let local_id = local.builtin(builtin).expect("local builtin seed");
            let unit_id = unit.builtin(builtin).expect("unit builtin seed");
            assert_eq!(local_id.index(), unit_id.index());
            assert_eq!(local.get(local_id), Some(&TypeKind::Builtin(builtin)));
            assert_eq!(unit.get(unit_id), Some(&UnitTypeKind::Builtin(builtin)));
        }
        let signed = BuiltinType::ALL.len();
        let unsigned = signed + 1;
        let error = unsigned + 1;

        assert_eq!(
            local.get(TypeId::new(signed)),
            Some(&TypeKind::IntegerLiteral(IntegerConstraint::Signed))
        );
        assert_eq!(
            unit.get(UnitTypeId::new(signed)),
            Some(&UnitTypeKind::IntegerLiteral(IntegerConstraint::Signed))
        );
        assert_eq!(
            local.get(TypeId::new(unsigned)),
            Some(&TypeKind::IntegerLiteral(IntegerConstraint::Unsigned))
        );
        assert_eq!(
            unit.get(UnitTypeId::new(unsigned)),
            Some(&UnitTypeKind::IntegerLiteral(IntegerConstraint::Unsigned))
        );
        assert_eq!(local.get(TypeId::new(error)), Some(&TypeKind::Error));
        assert_eq!(unit.get(UnitTypeId::new(error)), Some(&UnitTypeKind::Error));
        assert_eq!(local.len(), error + 1);
        assert_eq!(unit.len(), error + 1);
    }
}
