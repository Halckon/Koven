//! Read-only synchronous borrowed callback classification for C ABI v0.5 / v0.6.
//!
//! Maps Koven `CallableView { signature }`
//! parameters to C `(ret (*argN_fn)(arg_types..., void *user_data), void *argN_data)`.
//! Callbacks are strictly synchronous loans: the exported function must not retain
//! the function pointer or `user_data` after returning, and exceptions/unwinds must
//! not cross the C stack frame.

use crate::ssa::model::{
    CallableSignature, EntityType, LoanKind, Module, SequentialContainerKind, SsaTypeId,
    SsaTypeKind,
};

use super::{
    CAbiError, CScalarType,
    handle::{COpaqueHandleDef, COpaqueHandleRegistry},
    pod::{CPodStructDef, CPodStructRegistry},
};

/// Parameter kind accepted inside a read-only C ABI callback signature.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CCallbackParamKind {
    /// Fixed-width integer, `Boolean`, `Char`, `Float`, or `Double` passed by value.
    Scalar(CScalarType),
    /// Nullable scalar (`T?`) passed as `const T *` (`NULL` = `null`).
    NullableScalar(CScalarType),
    /// Read-only UTF-8 string view expanded to `(const uint8_t *, size_t)`.
    StringView,
    /// Nullable read-only UTF-8 string view expanded to `(const uint8_t *, size_t, bool)`.
    NullableStringView,
    /// Read-only scalar sequence view (`List<T>` / `Array<T>`) expanded to `(const T *, size_t)`.
    ScalarSliceView(CScalarType),
    /// Nullable read-only scalar sequence view (`List<T>?` / `Array<T>?`) expanded to `(const T *, size_t, bool)`.
    NullableScalarSliceView(CScalarType),
    /// Read-only POD value class sequence view (`List<S>` / `Array<S>`) expanded to `(const S *, size_t)`.
    PodStructSliceView(usize),
    /// Nullable read-only POD value class sequence view (`List<S>?` / `Array<S>?`) expanded to `(const S *, size_t, bool)`.
    NullablePodStructSliceView(usize),
    /// Read-only POD value class struct passed as `const S *`.
    PodStruct(usize),
    /// Nullable POD value class struct (`S?`) passed as `const S *` (`NULL` = `null`).
    NullablePodStruct(usize),
    /// Read-only borrowed opaque resource handle passed as `const Koven_T *`.
    OpaqueHandle(usize),
    /// Read-only borrowed nullable opaque resource handle passed as `const Koven_T *` (`NULL` = `null`).
    NullableOpaqueHandle(usize),
}

/// Nullable return kind written via out-pointer in a `bool (*cb)(..., T/S *out_val, void *user_data)` callback.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CCallbackNullableRet {
    /// Nullable scalar written to `T *out_val`.
    Scalar(CScalarType),
    /// Nullable POD value class written to `S *out_val`.
    PodStruct(usize),
}

/// One parameter of a C ABI callback signature.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CCallbackParam {
    /// C ABI representation of this callback parameter.
    pub kind: CCallbackParamKind,
    /// True when Koven's internal callable signature expects a loan pointer (`ptr`).
    pub is_loan: bool,
    /// Underlying SSA type id (used for POD struct / StringOwner / nullable trampoline lowering).
    pub(crate) ssa_type: SsaTypeId,
}

/// Classified C ABI contract for a synchronous borrowed callback parameter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CCallbackSignature {
    /// Ordered callback parameters before optional `T/S *out_val` and trailing `void *user_data`.
    pub params: Vec<CCallbackParam>,
    /// `None` represents `Unit` (`void`), `ret_pod_struct`, or `ret_nullable`.
    pub ret: Option<CScalarType>,
    /// When `Some((struct_idx, ssa_type))`, the callback writes its returned POD struct to `S *out_val`.
    pub(crate) ret_pod_struct: Option<(usize, SsaTypeId)>,
    /// When `Some((kind, ssa_type))`, the callback returns `bool` and writes its value to `out_val`.
    pub(crate) ret_nullable: Option<(CCallbackNullableRet, SsaTypeId)>,
    /// When `Some(ssa_type)`, the callback returns a UTF-8 `String` (or `String?` when
    /// `ret_string_nullable` is true) via the 2-stage caller buffer protocol
    /// `int32_t (*cb)(..., uint8_t *out_ptr, size_t out_cap, size_t *out_len, void *user_data)`.
    pub(crate) ret_string: Option<SsaTypeId>,
    /// True when `ret_string` represents `String?` (`0=ok`, `1=buffer_too_small`, `2=null`).
    pub(crate) ret_string_nullable: bool,
    /// True for `SsaTypeKind::CallableView` (`{ code, env }`), false for `FunctionPointer`.
    pub is_callable_view: bool,
}

impl CCallbackSignature {
    /// Returns true if any callback parameter or return type uses `bool`.
    pub fn needs_stdbool(&self) -> bool {
        self.ret == Some(CScalarType::Bool)
            || self.ret_nullable.is_some()
            || self.params.iter().any(|p| {
                matches!(
                    p.kind,
                    CCallbackParamKind::Scalar(CScalarType::Bool)
                        | CCallbackParamKind::NullableScalar(CScalarType::Bool)
                        | CCallbackParamKind::ScalarSliceView(CScalarType::Bool)
                        | CCallbackParamKind::NullableStringView
                        | CCallbackParamKind::NullableScalarSliceView(_)
                        | CCallbackParamKind::NullablePodStructSliceView(_)
                )
            })
    }

    /// Returns true if any callback parameter expands to a `size_t` slot (requiring `<stddef.h>`).
    pub fn needs_stddef(&self) -> bool {
        self.ret_string.is_some()
            || self.params.iter().any(|p| {
                matches!(
                    p.kind,
                    CCallbackParamKind::StringView
                        | CCallbackParamKind::NullableStringView
                        | CCallbackParamKind::ScalarSliceView(_)
                        | CCallbackParamKind::NullableScalarSliceView(_)
                        | CCallbackParamKind::PodStructSliceView(_)
                        | CCallbackParamKind::NullablePodStructSliceView(_)
                )
            })
    }

    /// Returns true if any callback parameter or return type uses `Char`.
    pub fn needs_unicode_check(&self) -> bool {
        self.ret == Some(CScalarType::Char)
            || matches!(
                self.ret_nullable,
                Some((CCallbackNullableRet::Scalar(CScalarType::Char), _))
            )
            || self.params.iter().any(|p| {
                matches!(
                    p.kind,
                    CCallbackParamKind::Scalar(CScalarType::Char)
                        | CCallbackParamKind::NullableScalar(CScalarType::Char)
                        | CCallbackParamKind::ScalarSliceView(CScalarType::Char)
                        | CCallbackParamKind::NullableScalarSliceView(CScalarType::Char)
                )
            })
    }

    /// Renders the C function-pointer parameter declaration `ret (*name)(..., void *user_data)`,
    /// disambiguating trailing parameter names so they never shadow any emitted POD or handle typedef.
    pub fn render_c_fn_ptr_param(
        &self,
        name: &str,
        pod_structs: &[CPodStructDef],
        opaque_handles: &[COpaqueHandleDef],
    ) -> String {
        use std::collections::BTreeSet;

        use super::render::fresh_c_param_name;

        let mut typedef_names: BTreeSet<&str> =
            pod_structs.iter().map(|s| s.name.as_str()).collect();
        for h in opaque_handles {
            typedef_names.insert(h.c_typedef.as_str());
        }
        let mut used_names = BTreeSet::new();
        used_names.insert(name.to_owned());

        let ret_ty = if self.ret_string.is_some() {
            "int32_t"
        } else if self.ret_nullable.is_some() {
            "bool"
        } else {
            match self.ret {
                Some(ty) => ty.c_type_name(),
                None => "void",
            }
        };
        let mut arg_types: Vec<String> = self
            .params
            .iter()
            .map(|p| match p.kind {
                CCallbackParamKind::Scalar(ty) => ty.c_type_name().to_owned(),
                CCallbackParamKind::NullableScalar(ty) => format!("const {} *", ty.c_type_name()),
                CCallbackParamKind::StringView => "const uint8_t *, size_t".to_owned(),
                CCallbackParamKind::NullableStringView => {
                    "const uint8_t *, size_t, bool".to_owned()
                }
                CCallbackParamKind::ScalarSliceView(ty) => {
                    format!("const {} *, size_t", ty.c_type_name())
                }
                CCallbackParamKind::NullableScalarSliceView(ty) => {
                    format!("const {} *, size_t, bool", ty.c_type_name())
                }
                CCallbackParamKind::PodStructSliceView(idx) => {
                    format!("const {} *, size_t", pod_structs[idx].name)
                }
                CCallbackParamKind::NullablePodStructSliceView(idx) => {
                    format!("const {} *, size_t, bool", pod_structs[idx].name)
                }
                CCallbackParamKind::PodStruct(idx) | CCallbackParamKind::NullablePodStruct(idx) => {
                    format!("const {} *", pod_structs[idx].name)
                }
                CCallbackParamKind::OpaqueHandle(idx)
                | CCallbackParamKind::NullableOpaqueHandle(idx) => {
                    format!("const {} *", opaque_handles[idx].c_typedef)
                }
            })
            .collect();
        if self.ret_string.is_some() {
            let out_ptr = fresh_c_param_name("out_ptr", &typedef_names, &mut used_names);
            let out_cap = fresh_c_param_name("out_cap", &typedef_names, &mut used_names);
            let out_len = fresh_c_param_name("out_len", &typedef_names, &mut used_names);
            arg_types.push(format!("uint8_t *{out_ptr}"));
            arg_types.push(format!("size_t {out_cap}"));
            arg_types.push(format!("size_t *{out_len}"));
        } else if let Some((struct_idx, _)) = self.ret_pod_struct {
            let out_val = fresh_c_param_name("out_val", &typedef_names, &mut used_names);
            arg_types.push(format!("{} *{out_val}", pod_structs[struct_idx].name));
        } else if let Some((kind, _)) = self.ret_nullable {
            let out_val = fresh_c_param_name("out_val", &typedef_names, &mut used_names);
            match kind {
                CCallbackNullableRet::Scalar(ty) => {
                    arg_types.push(format!("{} *{out_val}", ty.c_type_name()));
                }
                CCallbackNullableRet::PodStruct(struct_idx) => {
                    arg_types.push(format!("{} *{out_val}", pod_structs[struct_idx].name));
                }
            }
        }
        let user_data = fresh_c_param_name("user_data", &typedef_names, &mut used_names);
        arg_types.push(format!("void *{user_data}"));
        format!("{ret_ty} (*{name})({})", arg_types.join(", "))
    }

    /// Returns true if the callback has a `Boolean` return value that must be normalized.
    pub fn has_bool_return(&self) -> bool {
        self.ret == Some(CScalarType::Bool) || self.ret_nullable.is_some()
    }
}

/// Classifies a Koven `CallableSignature` under the v0.5 / v0.6 read-only callback contract.
pub(crate) fn classify_callback_signature(
    module: &Module,
    signature: &CallableSignature,
    is_callable_view: bool,
    pods: &mut CPodStructRegistry<'_>,
    handles: &mut COpaqueHandleRegistry<'_>,
) -> Result<CCallbackSignature, Result<CAbiError, &'static str>> {
    if signature.never_returns {
        return Err(Err(
            "never-returning callback signatures are excluded from C ABI",
        ));
    }
    let mut params = Vec::with_capacity(signature.parameters.len());
    for param in &signature.parameters {
        let (ty_id, is_loan) = match param {
            EntityType::Value(ty) => (*ty, false),
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            } => (*target, true),
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                ..
            } => {
                return Err(Err(
                    "inout parameters inside read-only callback signatures are excluded from C ABI",
                ));
            }
            EntityType::Place(_) => {
                return Err(Err(
                    "place parameters inside callback signatures are excluded from C ABI",
                ));
            }
        };
        let Some(kind) = module.type_kind(ty_id) else {
            return Err(Err("unknown SSA parameter type inside callback signature"));
        };
        let param_kind = if let Some(scalar) = CScalarType::from_ssa_kind(kind) {
            CCallbackParamKind::Scalar(scalar)
        } else if let SsaTypeKind::InlineNullable { inner, niche: true } = kind
            && matches!(module.type_kind(*inner), Some(SsaTypeKind::StringOwner))
        {
            if !is_loan {
                return Err(Err(
                    "by-value consuming nullable String parameters inside callback signatures are excluded from C ABI",
                ));
            }
            CCallbackParamKind::NullableStringView
        } else if let SsaTypeKind::InlineNullable { inner, niche: true } = kind
            && let Some(SsaTypeKind::SequentialContainer {
                kind: container_kind,
                element,
            }) = module.type_kind(*inner)
        {
            if is_loan
                && matches!(
                    container_kind,
                    SequentialContainerKind::Array | SequentialContainerKind::List
                )
            {
                let elem_kind = module.type_kind(*element);
                if let Some(scalar) = elem_kind
                    .and_then(CScalarType::from_ssa_kind)
                    .filter(|s| s.is_slice_view_element())
                {
                    CCallbackParamKind::NullableScalarSliceView(scalar)
                } else if matches!(elem_kind, Some(SsaTypeKind::Aggregate { .. })) {
                    let struct_idx = pods.register(module, *element)?;
                    CCallbackParamKind::NullablePodStructSliceView(struct_idx)
                } else {
                    return Err(Err(
                        "nullable callback sequence parameters currently support read-only List<T>? / Array<T>? of scalar types or POD value classes",
                    ));
                }
            } else {
                return Err(Err(
                    "nullable callback sequence parameters currently support read-only List<T>? / Array<T>? of scalar types or POD value classes",
                ));
            }
        } else if let SsaTypeKind::NullableHandle { inner }
        | SsaTypeKind::InlineNullable { inner, niche: true } = kind
            && matches!(
                module.type_kind(*inner),
                Some(SsaTypeKind::HeapOwner { boxed: false, .. })
            )
        {
            if !is_loan {
                return Err(Err(
                    "by-value consuming nullable opaque handle parameters inside callback signatures are excluded from C ABI",
                ));
            }
            let handle_idx = handles.register(module, *inner)?;
            CCallbackParamKind::NullableOpaqueHandle(handle_idx)
        } else if let SsaTypeKind::InlineNullable {
            inner,
            niche: false,
        } = kind
        {
            match module.type_kind(*inner) {
                Some(inner_kind) if CScalarType::from_ssa_kind(inner_kind).is_some() => {
                    CCallbackParamKind::NullableScalar(
                        CScalarType::from_ssa_kind(inner_kind).expect("checked Some"),
                    )
                }
                Some(SsaTypeKind::Aggregate { .. }) => {
                    let struct_idx = pods.register(module, *inner)?;
                    CCallbackParamKind::NullablePodStruct(struct_idx)
                }
                _ => {
                    return Err(Err(
                        "nullable callback parameters currently support scalar types, POD value classes, and borrowed opaque handles",
                    ));
                }
            }
        } else if let SsaTypeKind::SequentialContainer {
            kind: container_kind,
            element,
        } = kind
        {
            if is_loan
                && matches!(
                    container_kind,
                    SequentialContainerKind::Array | SequentialContainerKind::List
                )
            {
                let elem_kind = module.type_kind(*element);
                if let Some(scalar) = elem_kind
                    .and_then(CScalarType::from_ssa_kind)
                    .filter(|s| s.is_slice_view_element())
                {
                    CCallbackParamKind::ScalarSliceView(scalar)
                } else if matches!(elem_kind, Some(SsaTypeKind::Aggregate { .. })) {
                    let struct_idx = pods.register(module, *element)?;
                    CCallbackParamKind::PodStructSliceView(struct_idx)
                } else {
                    return Err(Err(
                        "callback sequence parameters currently support read-only List<T> / Array<T> of scalar types or POD value classes",
                    ));
                }
            } else {
                return Err(Err(
                    "callback sequence parameters currently support read-only List<T> / Array<T> of scalar types or POD value classes",
                ));
            }
        } else if matches!(kind, SsaTypeKind::StringOwner) {
            if !is_loan {
                return Err(Err(
                    "by-value consuming String parameters inside callback signatures are excluded from C ABI",
                ));
            }
            CCallbackParamKind::StringView
        } else if matches!(kind, SsaTypeKind::Aggregate { .. }) {
            let struct_idx = pods.register(module, ty_id)?;
            CCallbackParamKind::PodStruct(struct_idx)
        } else if matches!(kind, SsaTypeKind::HeapOwner { boxed: false, .. }) {
            if !is_loan {
                return Err(Err(
                    "by-value consuming opaque handle parameters inside callback signatures are excluded from C ABI",
                ));
            }
            let handle_idx = handles.register(module, ty_id)?;
            CCallbackParamKind::OpaqueHandle(handle_idx)
        } else {
            return Err(Err(
                "callback parameters currently support fixed-width integers, Boolean, Char, Float, Double, nullable scalars, String views, nullable String views, read-only scalar slices, nullable scalar slices, read-only POD value class slices, nullable POD value class slices, POD value classes, nullable POD value classes, borrowed opaque handles, and nullable borrowed opaque handles",
            ));
        };
        params.push(CCallbackParam {
            kind: param_kind,
            is_loan,
            ssa_type: ty_id,
        });
    }
    let (ret, ret_pod_struct, ret_nullable, ret_string, ret_string_nullable) = match signature
        .returns
        .as_slice()
    {
        [] => (None, None, None, None, false),
        [ty_id] => {
            let Some(kind) = module.type_kind(*ty_id) else {
                return Err(Err("unknown SSA return type inside callback signature"));
            };
            match kind {
                SsaTypeKind::Unit => (None, None, None, None, false),
                SsaTypeKind::StringOwner => (None, None, None, Some(*ty_id), false),
                SsaTypeKind::InlineNullable { inner, niche: true }
                    if matches!(module.type_kind(*inner), Some(SsaTypeKind::StringOwner)) =>
                {
                    (None, None, None, Some(*ty_id), true)
                }
                SsaTypeKind::Aggregate { .. } => {
                    let struct_idx = pods.register(module, *ty_id)?;
                    (None, Some((struct_idx, *ty_id)), None, None, false)
                }
                SsaTypeKind::InlineNullable {
                    inner,
                    niche: false,
                } => match module.type_kind(*inner) {
                    Some(inner_kind) if CScalarType::from_ssa_kind(inner_kind).is_some() => {
                        let scalar = CScalarType::from_ssa_kind(inner_kind).expect("checked Some");
                        (
                            None,
                            None,
                            Some((CCallbackNullableRet::Scalar(scalar), *ty_id)),
                            None,
                            false,
                        )
                    }
                    Some(SsaTypeKind::Aggregate { .. }) => {
                        let struct_idx = pods.register(module, *inner)?;
                        (
                            None,
                            None,
                            Some((CCallbackNullableRet::PodStruct(struct_idx), *ty_id)),
                            None,
                            false,
                        )
                    }
                    _ => {
                        return Err(Err(
                            "nullable callback return types currently support scalar types, String, and POD value classes",
                        ));
                    }
                },
                _ => {
                    let Some(scalar) = CScalarType::from_ssa_kind(kind) else {
                        return Err(Err(
                            "callback return type currently supports Unit, fixed-width integers, Boolean, Char, Float, Double, String, String?, POD value classes, and nullable scalars/POD value classes",
                        ));
                    };
                    (Some(scalar), None, None, None, false)
                }
            }
        }
        _ => {
            return Err(Err(
                "multiple return values inside callback signatures are excluded from C ABI",
            ));
        }
    };
    Ok(CCallbackSignature {
        params,
        ret,
        ret_pod_struct,
        ret_nullable,
        ret_string,
        ret_string_nullable,
        is_callable_view,
    })
}

#[cfg(test)]
mod tests {
    use crate::ssa::model::Program;

    use super::{
        CCallbackNullableRet, CCallbackParam, CCallbackParamKind, CCallbackSignature,
        COpaqueHandleDef, CPodStructDef, CScalarType, SsaTypeId,
    };

    #[test]
    fn render_c_fn_ptr_param_avoids_shadowing_typedefs_and_fn_name() {
        let mut program = Program::default();
        let module = program.add_module("cb_shadow");
        let ty = |index| SsaTypeId { module, index };

        let pods = vec![
            CPodStructDef {
                name: "out_val".to_owned(),
                fields: vec![],
                ssa_type: ty(0),
            },
            CPodStructDef {
                name: "out_ptr".to_owned(),
                fields: vec![],
                ssa_type: ty(1),
            },
        ];
        let handles = vec![COpaqueHandleDef {
            name: "UserData".to_owned(),
            c_typedef: "user_data".to_owned(),
            free_symbol: "free_user_data".to_owned(),
            ssa_type: ty(2),
        }];

        let pod_cb = CCallbackSignature {
            params: vec![CCallbackParam {
                kind: CCallbackParamKind::Scalar(CScalarType::Int32),
                is_loan: false,
                ssa_type: ty(3),
            }],
            ret: None,
            ret_pod_struct: Some((0, ty(0))),
            ret_nullable: None,
            ret_string: None,
            ret_string_nullable: false,
            is_callable_view: true,
        };
        assert_eq!(
            pod_cb.render_c_fn_ptr_param("cb_fn", &pods, &handles),
            "void (*cb_fn)(int32_t, out_val *out_val_p, void *user_data_p)"
        );

        let str_cb = CCallbackSignature {
            params: vec![],
            ret: None,
            ret_pod_struct: None,
            ret_nullable: None,
            ret_string: Some(ty(4)),
            ret_string_nullable: false,
            is_callable_view: true,
        };
        assert_eq!(
            str_cb.render_c_fn_ptr_param("cb_fn", &pods, &handles),
            "int32_t (*cb_fn)(uint8_t *out_ptr_p, size_t out_cap, size_t *out_len, void *user_data_p)"
        );

        let null_cb = CCallbackSignature {
            params: vec![],
            ret: None,
            ret_pod_struct: None,
            ret_nullable: Some((CCallbackNullableRet::Scalar(CScalarType::Char), ty(5))),
            ret_string: None,
            ret_string_nullable: false,
            is_callable_view: true,
        };
        assert_eq!(
            null_cb.render_c_fn_ptr_param("cb_fn", &pods, &handles),
            "bool (*cb_fn)(uint32_t *out_val_p, void *user_data_p)"
        );
        assert!(null_cb.has_bool_return());
        assert!(null_cb.needs_stdbool());
        assert!(null_cb.needs_unicode_check());
        assert!(!null_cb.needs_stddef());
        assert!(str_cb.needs_stddef());
        assert!(!str_cb.has_bool_return());
    }

    #[test]
    fn render_c_contract_comment_distinguishes_callback_handle_nullability_positions() {
        use super::super::{CFnAbiPlan, CParamPassing, CParamPlan, CResultPlan};

        let mut program = Program::default();
        let module = program.add_module("cb_nullability");
        let ty = |index| SsaTypeId { module, index };

        let handles = vec![COpaqueHandleDef {
            name: "Item".to_owned(),
            c_typedef: "Koven_Item".to_owned(),
            free_symbol: "Item_free".to_owned(),
            ssa_type: ty(0),
        }];
        let cb = CCallbackSignature {
            params: vec![
                CCallbackParam {
                    kind: CCallbackParamKind::StringView,
                    is_loan: true,
                    ssa_type: ty(1),
                },
                CCallbackParam {
                    kind: CCallbackParamKind::OpaqueHandle(0),
                    is_loan: true,
                    ssa_type: ty(0),
                },
                CCallbackParam {
                    kind: CCallbackParamKind::NullableOpaqueHandle(0),
                    is_loan: true,
                    ssa_type: ty(2),
                },
            ],
            ret: None,
            ret_pod_struct: None,
            ret_nullable: None,
            ret_string: None,
            ret_string_nullable: false,
            is_callable_view: true,
        };
        let plan = CFnAbiPlan {
            family: super::super::AbiFamily::C,
            target: super::super::CTarget::Aarch64AppleDarwin,
            export_name: "c_visit".to_owned(),
            internal_function: None,
            parameters: vec![CParamPlan {
                logical_index: 0,
                name: "cb".to_owned(),
                ty: None,
                passing: CParamPassing::CallbackFn(0),
                extension: super::super::CArgExtension::None,
                physical_slots: vec![],
                internal_shared_slot: false,
                ssa_type: None,
            }],
            result: CResultPlan::Void,
            result_ssa_type: None,
        };
        let comment = plan
            .render_c_contract_comment(&[], &handles, &[cb])
            .expect("callback contract comment");
        assert_eq!(
            comment,
            "/* Contract: cb: non-null synchronous borrowed callback (must not escape, arg2 non-null const Koven_Item*, arg3 nullable const Koven_Item*) */"
        );
    }
}
