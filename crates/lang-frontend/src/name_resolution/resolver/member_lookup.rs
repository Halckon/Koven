//! 成员名的扩展候选只取文件级声明；不把普通 member 变成未解析名称错误。
use super::*;

/// `Resolver::run` 首先创建文件作用域。
const FILE_SCOPE: ScopeId = ScopeId(0);

impl Resolver<'_> {
    pub(super) fn record_member_lookup(
        &mut self,
        span: Span,
        scope: ScopeId,
    ) -> Result<(), NameResolutionError> {
        let name = self.sources.slice(span)?;
        // Guide 05 扩展查找不做词法查询：local、参数与成员不遮蔽扩展。
        let target = self
            .lookup(FILE_SCOPE, Namespace::Value, name)
            .map(Self::target)
            .unwrap_or(ReferenceTarget::Unresolved);
        self.value_lookup_hints
            .push(NameReference::new(span, scope, Namespace::Value, target));
        Ok(())
    }
}

impl Resolver<'_> {
    pub(super) fn resolve_extension_this(
        &mut self,
        span: Span,
        scope: ScopeId,
    ) -> Result<(), NameResolutionError> {
        self.check_constant_this(span)?;
        if let Some(Binding::Single(symbol)) = self.lookup(scope, Namespace::Value, "this") {
            self.references.push(NameReference::new(
                span,
                scope,
                Namespace::Value,
                ReferenceTarget::Symbol(*symbol),
            ));
        }
        Ok(())
    }
}
