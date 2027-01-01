//! Target-independent named aggregate and heap-owner type construction.

use super::model::{
    EntityType, FunctionId, LoanKind, MapContainerKind, ModelError, Module, Ownership,
    SequentialContainerKind, SsaTypeId, SsaTypeKind,
};

impl Module {
    /// 返回本 module 唯一的 UTF-8 String owner identity。
    pub(crate) fn add_string_owner_type(&mut self) -> SsaTypeId {
        self.intern_type(SsaTypeKind::StringOwner)
    }

    pub(crate) fn add_aggregate_type(
        &mut self,
        name: impl Into<String>,
        fields: Vec<SsaTypeId>,
    ) -> Result<SsaTypeId, ModelError> {
        let name = name.into();
        self.check_new_type_name(&name)?;
        let ownership = self.aggregate_ownership(&fields)?;
        Ok(self.push_named_type(
            name.clone(),
            SsaTypeKind::Aggregate {
                name,
                fields,
                ownership,
            },
        ))
    }

    pub(crate) fn add_tagged_union_type(
        &mut self,
        name: impl Into<String>,
        variants: Vec<SsaTypeId>,
    ) -> Result<SsaTypeId, ModelError> {
        let name = name.into();
        self.check_new_type_name(&name)?;
        if variants.iter().any(|variant| {
            !matches!(
                self.type_kind(*variant),
                Some(SsaTypeKind::Aggregate { .. })
            )
        }) {
            return Err(ModelError::ExpectedAggregate {
                ty: variants.first().copied().unwrap_or(SsaTypeId {
                    module: self.id,
                    index: self.types.len(),
                }),
            });
        }
        let ownership = self.aggregate_ownership(&variants)?;
        Ok(self.push_named_type(
            name.clone(),
            SsaTypeKind::TaggedUnion {
                name,
                variants,
                ownership,
            },
        ))
    }

    pub(crate) fn declare_heap_owner(
        &mut self,
        name: impl Into<String>,
    ) -> Result<SsaTypeId, ModelError> {
        self.declare_unique_heap_owner(name.into(), false)
    }

    pub(crate) fn declare_box_owner(
        &mut self,
        name: impl Into<String>,
    ) -> Result<SsaTypeId, ModelError> {
        self.declare_unique_heap_owner(name.into(), true)
    }

    fn declare_unique_heap_owner(
        &mut self,
        name: String,
        boxed: bool,
    ) -> Result<SsaTypeId, ModelError> {
        self.check_new_type_name(&name)?;
        Ok(self.push_named_type(
            name.clone(),
            SsaTypeKind::HeapOwner {
                name,
                payload: None,
                boxed,
            },
        ))
    }

    pub(crate) fn define_heap_owner(
        &mut self,
        id: SsaTypeId,
        payload: SsaTypeId,
    ) -> Result<(), ModelError> {
        self.check_type_id(id)?;
        self.check_type_id(payload)?;
        if !matches!(
            self.type_kind(payload),
            Some(SsaTypeKind::Aggregate { .. } | SsaTypeKind::TaggedUnion { .. })
        ) {
            return Err(ModelError::ExpectedAggregate { ty: payload });
        }
        let kind = self
            .types
            .get_mut(id.index())
            .ok_or(ModelError::UnknownType { ty: id })?;
        let SsaTypeKind::HeapOwner {
            payload: definition,
            ..
        } = kind
        else {
            return Err(ModelError::ExpectedHeapOwner { ty: id });
        };
        if definition.is_some() {
            return Err(ModelError::TypeAlreadyDefined { ty: id });
        }
        *definition = Some(payload);
        Ok(())
    }

    pub(crate) fn declare_shared_owner(
        &mut self,
        name: impl Into<String>,
    ) -> Result<SsaTypeId, ModelError> {
        let name = name.into();
        self.check_new_type_name(&name)?;
        Ok(self.push_named_type(
            name.clone(),
            SsaTypeKind::SharedOwner {
                name,
                payload: None,
            },
        ))
    }

    pub(crate) fn define_shared_owner(
        &mut self,
        id: SsaTypeId,
        payload: SsaTypeId,
    ) -> Result<(), ModelError> {
        self.check_type_id(id)?;
        self.check_type_id(payload)?;
        if !self.type_is_defined(payload) {
            return Err(ModelError::UnknownType { ty: payload });
        }
        let kind = self
            .types
            .get_mut(id.index())
            .ok_or(ModelError::UnknownType { ty: id })?;
        let SsaTypeKind::SharedOwner {
            payload: definition,
            ..
        } = kind
        else {
            return Err(ModelError::ExpectedSharedOwner { ty: id });
        };
        if definition.is_some() {
            return Err(ModelError::TypeAlreadyDefined { ty: id });
        }
        *definition = Some(payload);
        Ok(())
    }

    /// 为经容器 handle 递归的内联类型先占一个身份；[`Self::define_recursive_inline_type`]
    /// 随后补上布局。递归必经容器 owner，所以它一定是 MoveOnly。
    pub(crate) fn declare_recursive_inline_type(
        &mut self,
        name: impl Into<String>,
        tagged: bool,
    ) -> Result<SsaTypeId, ModelError> {
        let name = name.into();
        self.check_new_type_name(&name)?;
        let ownership = Ownership::MoveOnly;
        let kind = if tagged {
            SsaTypeKind::TaggedUnion {
                name: name.clone(),
                variants: Vec::new(),
                ownership,
            }
        } else {
            SsaTypeKind::Aggregate {
                name: name.clone(),
                fields: Vec::new(),
                ownership,
            }
        };
        Ok(self.push_named_type(name, kind))
    }

    /// 补上先前声明的成员；成员不含 MoveOnly 类型说明声明并非来自容器递归。
    pub(crate) fn define_recursive_inline_type(
        &mut self,
        id: SsaTypeId,
        members: Vec<SsaTypeId>,
    ) -> Result<(), ModelError> {
        self.check_type_id(id)?;
        if self.aggregate_ownership(&members)? != Ownership::MoveOnly {
            return Err(ModelError::ExpectedAggregate { ty: id });
        }
        match &mut self.types[id.index()] {
            SsaTypeKind::Aggregate { fields, .. } if fields.is_empty() => *fields = members,
            SsaTypeKind::TaggedUnion { variants, .. } if variants.is_empty() => *variants = members,
            _ => return Err(ModelError::ExpectedAggregate { ty: id }),
        }
        Ok(())
    }

    pub(crate) fn add_sequential_container_type(
        &mut self,
        kind: SequentialContainerKind,
        element: SsaTypeId,
    ) -> Result<SsaTypeId, ModelError> {
        self.check_type_id(element)?;
        Ok(self.intern_type(SsaTypeKind::SequentialContainer { kind, element }))
    }

    pub(crate) fn add_map_container_type(
        &mut self,
        kind: MapContainerKind,
        key: SsaTypeId,
        value: SsaTypeId,
    ) -> Result<SsaTypeId, ModelError> {
        self.check_type_id(key)?;
        self.check_type_id(value)?;
        Ok(self.intern_type(SsaTypeKind::MapContainer { kind, key, value }))
    }

    /// 建立 pointer-like owner 的可空身份。递归载荷可先引用声明，verifier 要求最终定义。
    pub(crate) fn add_nullable_handle_type(
        &mut self,
        inner: SsaTypeId,
    ) -> Result<SsaTypeId, ModelError> {
        self.check_type_id(inner)?;
        if !matches!(
            self.type_kind(inner),
            Some(SsaTypeKind::HeapOwner { .. } | SsaTypeKind::SharedOwner { .. })
        ) {
            return Err(ModelError::ExpectedPointerLikeOwner { ty: inner });
        }
        Ok(self.intern_type(SsaTypeKind::NullableHandle { inner }))
    }

    pub(crate) fn type_ownership(&self, id: SsaTypeId) -> Option<Ownership> {
        match self.type_kind(id)? {
            SsaTypeKind::ScopedOwningCallable
            | SsaTypeKind::Thread { .. }
            | SsaTypeKind::ChannelEndpoint { .. }
            | SsaTypeKind::NetHandle
            | SsaTypeKind::FileHandle
            // 不可复制：独占访问只随闭包环境存在一份。
            | SsaTypeKind::ExclusiveReference { .. } => Some(Ownership::MoveOnly),
            SsaTypeKind::Unit
            | SsaTypeKind::Uninhabited
            | SsaTypeKind::Boolean
            | SsaTypeKind::Char
            | SsaTypeKind::Float32
            | SsaTypeKind::Float64
            | SsaTypeKind::Integer { .. } => Some(Ownership::Copyable),
            SsaTypeKind::SharedReference { .. } | SsaTypeKind::CallableView { .. } => {
                Some(Ownership::Copyable)
            }
            SsaTypeKind::Opaque { ownership, .. }
            | SsaTypeKind::ZeroSized { ownership, .. }
            | SsaTypeKind::Aggregate { ownership, .. }
            | SsaTypeKind::TaggedUnion { ownership, .. } => Some(*ownership),
            SsaTypeKind::HeapOwner { .. }
            | SsaTypeKind::SharedOwner { .. }
            | SsaTypeKind::StringOwner
            | SsaTypeKind::NullableHandle { .. } => Some(Ownership::MoveOnly),
            SsaTypeKind::InlineNullable { inner, .. } => self.type_ownership(*inner),
            SsaTypeKind::RangeView { .. }
            | SsaTypeKind::SequentialContainer { .. }
            | SsaTypeKind::MapContainer { .. } => Some(Ownership::MoveOnly),
            SsaTypeKind::FunctionPointer { .. } | SsaTypeKind::ConcreteClosure { .. } => {
                Some(Ownership::MoveOnly)
            }
        }
    }

    pub(crate) fn type_is_defined(&self, id: SsaTypeId) -> bool {
        match self.type_kind(id) {
            Some(
                SsaTypeKind::HeapOwner { payload, .. } | SsaTypeKind::SharedOwner { payload, .. },
            ) => payload.is_some(),
            Some(_) => true,
            None => false,
        }
    }

    pub(crate) fn type_kind(&self, id: SsaTypeId) -> Option<&SsaTypeKind> {
        (id.module() == self.id)
            .then(|| self.types.get(id.index()))
            .flatten()
    }

    pub(crate) fn aggregate_fields(&self, id: SsaTypeId) -> Option<&[SsaTypeId]> {
        match self.type_kind(id)? {
            SsaTypeKind::Aggregate { fields, .. } => Some(fields),
            _ => None,
        }
    }

    pub(crate) fn heap_payload(&self, id: SsaTypeId) -> Option<SsaTypeId> {
        match self.type_kind(id)? {
            SsaTypeKind::HeapOwner { payload, .. } => *payload,
            _ => None,
        }
    }

    pub(crate) fn box_payload(&self, id: SsaTypeId) -> Option<SsaTypeId> {
        match self.type_kind(id)? {
            SsaTypeKind::HeapOwner {
                payload,
                boxed: true,
                ..
            } => *payload,
            _ => None,
        }
    }

    pub(crate) fn shared_payload(&self, id: SsaTypeId) -> Option<SsaTypeId> {
        match self.type_kind(id)? {
            SsaTypeKind::SharedOwner { payload, .. } => *payload,
            _ => None,
        }
    }

    pub(crate) fn nullable_inner(&self, ty: SsaTypeId) -> Option<SsaTypeId> {
        match self.type_kind(ty)? {
            SsaTypeKind::NullableHandle { inner } | SsaTypeKind::InlineNullable { inner, .. } => {
                (!self.is_null_only(ty)).then_some(*inner)
            }
            _ => self.presence_payload_type(ty),
        }
    }

    /// 可空 Map 键（含结构键的字段）的 `(载荷, 是否用空指针 niche)`：真实的内联可空类型，
    /// 或已登记的 Map 查询结果。普通 aggregate 不是可空键；载荷是否可哈希由调用方继续检查。
    pub(crate) fn nullable_map_key_payload(&self, ty: SsaTypeId) -> Option<(SsaTypeId, bool)> {
        if let Some((inner, niche)) = self.inline_nullable(ty) {
            return (inline_nullable_niche(self, inner) == Some(niche)).then_some((inner, niche));
        }
        let inner = self.map_result_value(ty)?;
        self.valid_map_result_type(ty, inner)
            .then_some((inner, false))
    }

    pub(crate) fn tagged_variants(&self, id: SsaTypeId) -> Option<&[SsaTypeId]> {
        match self.type_kind(id)? {
            SsaTypeKind::TaggedUnion { variants, .. } => Some(variants),
            _ => None,
        }
    }

    pub(crate) fn sequential_container(
        &self,
        id: SsaTypeId,
    ) -> Option<(SequentialContainerKind, SsaTypeId)> {
        match self.type_kind(id)? {
            SsaTypeKind::SequentialContainer { kind, element } => Some((*kind, *element)),
            _ => None,
        }
    }

    pub(crate) fn map_container(
        &self,
        id: SsaTypeId,
    ) -> Option<(MapContainerKind, SsaTypeId, SsaTypeId)> {
        match self.type_kind(id)? {
            SsaTypeKind::MapContainer { kind, key, value } => Some((*kind, *key, *value)),
            _ => None,
        }
    }

    /// Flattened owned Map.remove returns the same canonical nullable slot,
    /// not an additional wrapper or an arbitrary same-type result.
    pub(in crate::ssa) fn flattened_heap_map_remove_ssa(
        &self,
        key: SsaTypeId,
        value: SsaTypeId,
        result: SsaTypeId,
    ) -> bool {
        value == result
            && matches!(
                self.type_kind(key),
                Some(SsaTypeKind::Integer {
                    bits: 32,
                    signed: true
                })
            )
            && self.type_ownership(value) == Some(Ownership::MoveOnly)
            && matches!(self.type_kind(value), Some(SsaTypeKind::NullableHandle { inner })
                if matches!(self.type_kind(*inner), Some(SsaTypeKind::HeapOwner { boxed: false, .. }))
                    && self.type_ownership(*inner) == Some(Ownership::MoveOnly))
    }

    fn aggregate_ownership(&self, fields: &[SsaTypeId]) -> Result<Ownership, ModelError> {
        let mut ownership = lang_codegen_kernel::ssa_type_ownership::SsaOwnership::Copyable;
        for field in fields {
            self.check_type_id(*field)?;
            let field_own = match self.type_ownership(*field) {
                Some(Ownership::MoveOnly) => {
                    lang_codegen_kernel::ssa_type_ownership::SsaOwnership::MoveOnly
                }
                _ => lang_codegen_kernel::ssa_type_ownership::SsaOwnership::Copyable,
            };
            ownership =
                lang_codegen_kernel::ssa_type_ownership::join_ssa_ownership(ownership, field_own);
        }
        Ok(match ownership {
            lang_codegen_kernel::ssa_type_ownership::SsaOwnership::Copyable => Ownership::Copyable,
            lang_codegen_kernel::ssa_type_ownership::SsaOwnership::MoveOnly => Ownership::MoveOnly,
        })
    }

    pub(super) fn check_new_type_name(&self, name: &str) -> Result<(), ModelError> {
        if name.is_empty() {
            return Err(ModelError::EmptyTypeName);
        }
        if self.named_type_ids.contains_key(name) {
            return Err(ModelError::DuplicateTypeName {
                name: name.to_owned(),
            });
        }
        Ok(())
    }

    pub(super) fn push_named_type(&mut self, name: String, kind: SsaTypeKind) -> SsaTypeId {
        let id = SsaTypeId {
            module: self.id,
            index: self.types.len(),
        };
        self.types.push(kind);
        self.named_type_ids.insert(name, id);
        id
    }

    pub(super) fn check_type_id(&self, ty: SsaTypeId) -> Result<(), ModelError> {
        if ty.module() != self.id {
            return Err(ModelError::WrongTypeOwner {
                expected: self.id,
                actual: ty.module(),
            });
        }
        self.type_kind(ty)
            .map(|_| ())
            .ok_or(ModelError::UnknownType { ty })
    }

    /// Interns `T?` for an inline inner type. Pointer-like owners keep `NullableHandle`;
    /// String and sequential containers use the null data-pointer niche.
    pub(crate) fn add_inline_nullable_type(
        &mut self,
        inner: SsaTypeId,
    ) -> Result<SsaTypeId, ModelError> {
        self.check_type_id(inner)?;
        let niche = self
            .type_is_defined(inner)
            .then(|| inline_nullable_niche(self, inner))
            .flatten()
            .ok_or(ModelError::ExpectedInlineNullableInner { ty: inner })?;
        Ok(self.intern_type(SsaTypeKind::InlineNullable { inner, niche }))
    }

    /// Returns `(inner, niche)` for an ADR-0033 inline nullable type.
    pub(crate) fn inline_nullable(&self, ty: SsaTypeId) -> Option<(SsaTypeId, bool)> {
        match self.type_kind(ty)? {
            SsaTypeKind::InlineNullable { inner, niche } => Some((*inner, *niche)),
            _ => None,
        }
    }

    /// Tagged scalar equality compares the payload only when both values are present.
    pub(crate) fn inline_nullable_scalar_equality_inner(
        &self,
        ty: SsaTypeId,
    ) -> Option<&SsaTypeKind> {
        let (inner, niche) = self.inline_nullable(ty)?;
        let kind = self.type_kind(inner)?;
        (!niche
            && matches!(
                kind,
                SsaTypeKind::Boolean
                    | SsaTypeKind::Char
                    | SsaTypeKind::Integer { .. }
                    | SsaTypeKind::Float32
                    | SsaTypeKind::Float64
            ))
        .then_some(kind)
    }

    pub(crate) fn add_integer_range_type(
        &mut self,
        endpoint: SsaTypeId,
    ) -> Result<SsaTypeId, ModelError> {
        self.check_type_id(endpoint)?;
        if !matches!(
            self.type_kind(endpoint),
            Some(SsaTypeKind::Integer { bits, signed })
                if lang_codegen_kernel::inline_nullable_niche::is_valid_integer_range_endpoint(
                    *signed, *bits
                )
        ) {
            return Err(ModelError::ExpectedAggregate { ty: endpoint });
        }
        if let Some((&range, _)) = self.integer_ranges.iter().find(|(_, ty)| **ty == endpoint) {
            return Ok(range);
        }
        let empty = self.intern_type(SsaTypeKind::Boolean);
        let range = self.add_aggregate_type(
            format!("$integer.range.t{}", endpoint.index()),
            vec![endpoint, endpoint, empty],
        )?;
        self.integer_ranges.insert(range, endpoint);
        Ok(range)
    }

    pub(crate) fn integer_range_endpoint(&self, range: SsaTypeId) -> Option<SsaTypeId> {
        self.integer_ranges.get(&range).copied()
    }

    pub(super) fn valid_integer_range_type(&self, range: SsaTypeId, endpoint: SsaTypeId) -> bool {
        let Some([first, last, empty]) = self.aggregate_fields(range) else {
            return false;
        };
        matches!(
            self.type_kind(endpoint),
            Some(SsaTypeKind::Integer { bits, signed })
                if lang_codegen_kernel::inline_nullable_niche::is_valid_integer_range_endpoint(
                    *signed, *bits
                )
        ) && *first == endpoint
            && *last == endpoint
            && matches!(self.type_kind(*empty), Some(SsaTypeKind::Boolean))
            && self.type_ownership(range) == Some(Ownership::Copyable)
    }

    /// Associate a compiler-only body; callers cannot turn this into an ordinary owned call.
    pub(crate) fn set_deinit(
        &mut self,
        owner: SsaTypeId,
        function: FunctionId,
    ) -> Result<(), ModelError> {
        if !valid_deinit_signature(self, owner, function) {
            return Err(ModelError::InvalidDeinit { owner, function });
        }
        if self.deinits.contains_key(&owner) {
            return Err(ModelError::DeinitAlreadyDefined { owner });
        }
        self.deinits.insert(owner, function);
        Ok(())
    }

    pub(crate) fn deinit(&self, owner: SsaTypeId) -> Option<FunctionId> {
        self.deinits.get(&owner).copied()
    }
}

pub(super) fn valid_deinit_signature(
    module: &Module,
    owner: SsaTypeId,
    function: FunctionId,
) -> bool {
    // SPEC-0891：intrinsic Box 不承载用户 deinit；内核只接收“用户 HeapOwner”布尔。
    let is_heap_owner = matches!(
        module.type_kind(owner),
        Some(SsaTypeKind::HeapOwner { boxed: false, .. })
    );
    let Some(function) = module.function(function) else {
        return false;
    };
    lang_codegen_kernel::deinit_signature_gate::is_valid_deinit_signature(
        is_heap_owner,
        function.receiver
            == Some(EntityType::Loan {
                kind: LoanKind::Shared,
                target: owner,
            }),
        function.return_types.len(),
        function.never_returns,
    )
}

/// `Some(niche)` when `inner` may carry an inline nullable wrapper, `None` otherwise.
pub(super) fn inline_nullable_niche(module: &Module, inner: SsaTypeId) -> Option<bool> {
    use SsaTypeKind::{Boolean, Char, Float32, Float64, Integer, Uninhabited, Unit};

    let (kind, has_presence) = match module.type_kind(inner)? {
        // SPEC-0891：Unit? 与其他标量同用独立存在位（SPEC-0778）。
        Boolean | Char | Float32 | Float64 | Integer { .. } | Uninhabited | Unit => (
            lang_codegen_kernel::inline_nullable_niche::InlineNullableInnerKind::ScalarOrUninhabited,
            false,
        ),
        SsaTypeKind::Aggregate { .. } => (
            lang_codegen_kernel::inline_nullable_niche::InlineNullableInnerKind::Aggregate,
            module.presence_payload_type(inner).is_some(),
        ),
        SsaTypeKind::TaggedUnion { .. } => (
            lang_codegen_kernel::inline_nullable_niche::InlineNullableInnerKind::TaggedUnion,
            false,
        ),
        SsaTypeKind::StringOwner | SsaTypeKind::SequentialContainer { .. } => (
            lang_codegen_kernel::inline_nullable_niche::InlineNullableInnerKind::NichePointerOwner,
            false,
        ),
        _ => (
            lang_codegen_kernel::inline_nullable_niche::InlineNullableInnerKind::Unsupported,
            false,
        ),
    };
    lang_codegen_kernel::inline_nullable_niche::classify_inline_nullable_niche(kind, has_presence)
}

#[cfg(test)]
mod closure_runtime_tests;
