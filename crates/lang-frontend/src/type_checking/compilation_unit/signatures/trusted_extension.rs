//! SPEC-0966（Guide 05 可信扩展声明）：签名阶段的统一准入，取代按函数名登记的 String 白名单。
use super::*;
use crate::type_checking::{
    CallableResultSource, IntrinsicTypeConstructor, TrustedExtensionBinding,
};

impl SignatureCollector<'_> {
    /// 可信标准源中的扩展声明：
    /// - `borrow` receiver：
    ///   - owned 结果：receiver 属于 Guide 05 集合的扩展函数/属性一律可绑定；
    ///   - `borrow T from this` 结果（L16 批次 C）：非属性、receiver 为单参 `Array`/`List`/`MutableList`/`View` 的扩展函数可绑定。
    /// - `inout` receiver（S3 批次 B）：非属性、owned 结果、receiver 为单参 `Array<T>` 或 `MutableList<T>` 的扩展函数可绑定。
    ///
    /// 函数名、参数与具体结果类型不再参与准入。N1a carrier 扩展由范围绑定单独表达。
    pub(super) fn bind_trusted_extension(
        &self,
        source: SourceUnitId,
        target: UnitCallableTarget,
        receiver: UnitCallableReceiver,
        contract: CallableResultSource,
        is_property: bool,
    ) -> Option<TrustedExtensionBinding<UnitCallableTarget, UnitTypeId>> {
        let contract_allowed = match (receiver.mode(), contract) {
            (ParameterMode::Borrow, CallableResultSource::Owned) => {
                self.is_trusted_extension_receiver(receiver.ty(), is_property)
            }
            (ParameterMode::Borrow, CallableResultSource::Borrow(borrow)) => {
                !is_property
                    && borrow.origin() == crate::type_checking::BorrowReturnOrigin::Receiver
                    && self.is_sequential_or_view_receiver(receiver.ty())
            }
            (ParameterMode::Inout, CallableResultSource::Owned) => {
                !is_property && self.is_mutable_sequential_receiver(receiver.ty())
            }
            _ => false,
        };
        if !matches!(target, UnitCallableTarget::Declaration(_)) || !contract_allowed {
            return None;
        }
        let source = self.inputs[source.index()].source_id();
        TrustedExtensionBinding::bind(
            self.environment.is_trusted_extension_source(source),
            source,
            target,
            receiver.ty(),
            receiver.mode(),
            receiver.declaration_span(),
            is_property,
        )
    }

    fn is_mutable_sequential_receiver(&self, ty: UnitTypeId) -> bool {
        matches!(
            self.types.get(ty),
            Some(UnitTypeKind::Intrinsic {
                constructor:
                    IntrinsicTypeConstructor::Array | IntrinsicTypeConstructor::MutableList,
                arguments,
            }) if arguments.len() == 1
        )
    }

    fn is_sequential_or_view_receiver(&self, ty: UnitTypeId) -> bool {
        matches!(
            self.types.get(ty),
            Some(UnitTypeKind::Intrinsic {
                constructor:
                    IntrinsicTypeConstructor::Array
                    | IntrinsicTypeConstructor::List
                    | IntrinsicTypeConstructor::MutableList
                    | IntrinsicTypeConstructor::View,
                arguments,
            }) if arguments.len() == 1
        )
    }

    /// 声明来源是否为可信标准源；用于区分 L0176（用户源码）与 L0164（可信源超出集合）。
    pub(super) fn is_trusted_extension_unit(&self, source: SourceUnitId) -> bool {
        self.environment
            .is_trusted_extension_source(self.inputs[source.index()].source_id())
    }

    /// receiver 类型集合：八种整数、Float、Double、Char、Boolean、String，
    /// 单参数的 Array/List/MutableList/View（元素可为具体类型或类型参数），v0.91 双参数的
    /// Map/MutableMap（键值同样可为具体类型或类型参数；键的 Hashable 准入由既有 Map 类型检查负责），
    /// 以及仅限扩展属性的 `koven.time.Duration`（v0.96）与 `IntRange`/`LongRange`。
    fn is_trusted_extension_receiver(&self, ty: UnitTypeId, is_property: bool) -> bool {
        match self.types.get(ty) {
            Some(UnitTypeKind::Builtin(BuiltinType::IntRange | BuiltinType::LongRange)) => {
                is_property
            }
            Some(UnitTypeKind::Builtin(builtin)) => matches!(
                builtin,
                BuiltinType::Byte
                    | BuiltinType::Short
                    | BuiltinType::Int
                    | BuiltinType::Long
                    | BuiltinType::UByte
                    | BuiltinType::UShort
                    | BuiltinType::UInt
                    | BuiltinType::ULong
                    | BuiltinType::Float
                    | BuiltinType::Double
                    | BuiltinType::Char
                    | BuiltinType::Boolean
                    | BuiltinType::String
            ),
            Some(UnitTypeKind::Intrinsic {
                constructor:
                    IntrinsicTypeConstructor::Array
                    | IntrinsicTypeConstructor::List
                    | IntrinsicTypeConstructor::MutableList
                    | IntrinsicTypeConstructor::View,
                arguments,
            }) => arguments.len() == 1,
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap,
                arguments,
            }) => arguments.len() == 2,
            // L6b（Guide 05 / Guide 13）：仅允许 `koven.time.Duration` 声明可信扩展属性。
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) => {
                is_property
                    && arguments.is_empty()
                    && self
                        .names
                        .index()
                        .declarations()
                        .get(declaration.index())
                        .is_some_and(|decl| {
                            let name_span = decl.name_span();
                            self.environment
                                .is_authorized_time_source(name_span.source_id())
                                && self.sources.slice(name_span) == Ok("Duration")
                        })
            }
            _ => false,
        }
    }
}
