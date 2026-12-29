//! 容器元素与 Map 槽位的目标布局核对；与 handle 布局分开，使元素可以递归引用容器。
use super::*;

impl LayoutCalculator<'_, '_> {
    /// 核对每种容器的元素步长与 Map 槽位可在目标上寻址。
    pub(super) fn check_container_storage(&mut self) -> Result<(), LlvmAdapterError> {
        let module = self.module;
        for (index, kind) in module.types.iter().enumerate() {
            let ty = SsaTypeId {
                module: module.id,
                index,
            };
            match kind {
                SsaTypeKind::SequentialContainer { element, .. } => {
                    let element = self.dependency(*element)?;
                    self.check_quantity(ty, LayoutQuantity::Stride, element.size)?;
                }
                SsaTypeKind::MapContainer { key, value, .. } => {
                    let key = self.dependency(*key)?;
                    let value = self.dependency(*value)?;
                    let state = self.llvm_layout(self.context.i32_type().into());
                    let slot =
                        self.record(ty, &[state, key, value, self.size_layout, self.size_layout])?;
                    self.check_quantity(ty, LayoutQuantity::Stride, slot.size)?;
                    self.checked(ty, LayoutQuantity::Stride, slot)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}
