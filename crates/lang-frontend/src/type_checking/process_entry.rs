//! Guide 13「Conventional `main`」的进程入口签名形状，供 native 入口选择与编辑器工具共用。

use crate::name_resolution::DeclarationId;

use super::{
    BuiltinType, CompilationUnitTypes, IntrinsicTypeConstructor, ParameterMode,
    UnitCallableSignature, UnitCallableTarget, UnitTypeKind,
};

impl CompilationUnitTypes {
    /// 返回形状符合进程入口的顶层函数签名：非泛型、非扩展，零参数或单个 Borrow `Array<String>`。
    /// 函数名与返回类型不在此判定，由调用方检查。
    ///
    /// native 入口选择原先不查 receiver：用户源码的扩展声明先被 L0176 拒绝，到不了那里；
    /// 编辑器会分析有错误的源码，须在此显式排除。
    #[must_use]
    pub fn process_entry_callable(
        &self,
        declaration: DeclarationId,
    ) -> Option<&UnitCallableSignature> {
        let callable = self.signatures().declaration(declaration)?.callable()?;
        let parameters_match = match callable.parameters() {
            [] => true,
            [parameter] => {
                parameter.mode() == ParameterMode::Borrow
                    && matches!(
                        self.types().get(parameter.ty()),
                        Some(UnitTypeKind::Intrinsic {
                            constructor: IntrinsicTypeConstructor::Array,
                            arguments,
                        }) if matches!(arguments.as_slice(), [string]
                            if self.types().get(*string)
                                == Some(&UnitTypeKind::Builtin(BuiltinType::String)))
                    )
            }
            _ => false,
        };
        (parameters_match
            && callable.target() == UnitCallableTarget::Declaration(declaration)
            && callable.type_parameters().is_empty()
            && callable.receiver().is_none())
        .then_some(callable)
    }
}
