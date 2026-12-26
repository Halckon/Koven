//! `Result` 函数载荷布局在类型映射中的存取入口（SPEC-1383）。
use super::super::closure::stored;
use super::*;

impl UnitTypeLowering {
    pub(in crate::ssa) fn stored_callables(&self) -> &StoredCallables {
        &self.stored_callables
    }

    pub(in crate::ssa::unit_lower) fn stored_callables_mut(&mut self) -> &mut StoredCallables {
        &mut self.stored_callables
    }

    /// 在当前映射内递归登记组成类型；待定义的 owner 留给最外层入口完成。
    pub(in crate::ssa::unit_lower) fn intern_nested(
        &mut self,
        module: &mut Module,
        typed: &CompilationUnitTypes,
        ty: UnitTypeId,
        span: Span,
    ) -> Result<SsaTypeId, LoweringError> {
        self.intern_inner(module, typed, ty, span)
    }

    pub(in crate::ssa::unit_lower) fn intern_stored_callable(
        &mut self,
        module: &mut Module,
        typed: &CompilationUnitTypes,
        ty: UnitTypeId,
        span: Span,
    ) -> Result<SsaTypeId, LoweringError> {
        let id = stored::intern(self, module, typed, ty, span)?;
        self.define_pending_owners(module, typed)?;
        Ok(id)
    }

    /// 枚举载荷字段的类型。`Result` 的函数载荷使用其唯一布局，且不进入 `type_ids`：
    /// Borrow 函数形参的同一类型是 callable view。
    pub(super) fn intern_payload(
        &mut self,
        module: &mut Module,
        typed: &CompilationUnitTypes,
        declaration: DeclarationId,
        ty: UnitTypeId,
        span: Span,
    ) -> Result<SsaTypeId, LoweringError> {
        if matches!(typed.types().get(ty), Some(UnitTypeKind::Function { .. }))
            && self.stored_callables.holds(declaration)
        {
            return stored::intern(self, module, typed, ty, span);
        }
        self.intern_inner(module, typed, ty, span)
    }
}
