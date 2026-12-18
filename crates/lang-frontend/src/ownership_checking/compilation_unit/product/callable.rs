//! Read-only queries for closure capture and environment ownership.
use super::*;

impl CompilationUnitOwnership {
    /// 返回 lambda/source 顺序稳定的 capture 输入事实。
    #[must_use]
    pub fn captures(&self) -> &[UnitClosureCaptureDescriptor] {
        &self.captures
    }

    /// 返回指定 source-qualified lambda 的 capture 输入事实。
    pub fn captures_of(
        &self,
        lambda: UnitExpressionId,
    ) -> impl Iterator<Item = &UnitClosureCaptureDescriptor> {
        self.captures
            .iter()
            .filter(move |capture| capture.lambda() == lambda)
    }

    /// 查询具体 lambda environment 的能力事实。
    #[must_use]
    pub fn closure(&self, expression: UnitExpressionId) -> Option<UnitClosureDescriptor> {
        self.closures
            .iter()
            .copied()
            .find(|closure| closure.expression() == expression)
    }

    /// 返回 source/lambda 顺序稳定的 closure environment 能力事实。
    #[must_use]
    pub fn closures(&self) -> &[UnitClosureDescriptor] {
        &self.closures
    }
}
