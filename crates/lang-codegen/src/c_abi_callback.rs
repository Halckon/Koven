//! Read-only synchronous borrowed callback classification for C ABI v0.5 / v0.6.
//!
//! Maps Koven `CallableView { signature }`
//! parameters to C `(ret (*argN_fn)(arg_types..., void *user_data), void *argN_data)`.
//! Callbacks are strictly synchronous loans: the exported function must not retain
//! the function pointer or `user_data` after returning, and exceptions/unwinds must
//! not cross the C stack frame.

use crate::ssa::model::{CallableSignature, EntityType, LoanKind, Module, SsaTypeId, SsaTypeKind};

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
    /// Read-only UTF-8 string view expanded to `(const uint8_t *, size_t)`.
    StringView,
    /// Read-only POD value class struct passed as `const S *`.
    PodStruct(usize),
    /// Read-only borrowed opaque resource handle passed as `const Koven_T *`.
    OpaqueHandle(usize),
}

/// One parameter of a C ABI callback signature.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CCallbackParam {
    /// C ABI representation of this callback parameter.
    pub kind: CCallbackParamKind,
    /// True when Koven's internal callable signature expects a loan pointer (`ptr`).
    pub is_loan: bool,
    /// Underlying SSA type id (used for POD struct / StringOwner trampoline lowering).
    pub(crate) ssa_type: SsaTypeId,
}

/// Classified C ABI contract for a synchronous borrowed callback parameter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CCallbackSignature {
    /// Ordered callback parameters before the trailing `void *user_data`.
    pub params: Vec<CCallbackParam>,
    /// `None` represents `Unit` (`void`).
    pub ret: Option<CScalarType>,
    /// True for `SsaTypeKind::CallableView` (`{ code, env }`), false for `FunctionPointer`.
    pub is_callable_view: bool,
}

impl CCallbackSignature {
    /// Returns true if any callback parameter or return type uses `bool`.
    pub fn needs_stdbool(&self) -> bool {
        self.ret == Some(CScalarType::Bool)
            || self
                .params
                .iter()
                .any(|p| p.kind == CCallbackParamKind::Scalar(CScalarType::Bool))
    }

    /// Returns true if any callback parameter expands to a `size_t` slot (requiring `<stddef.h>`).
    pub fn needs_stddef(&self) -> bool {
        self.params
            .iter()
            .any(|p| p.kind == CCallbackParamKind::StringView)
    }

    /// Returns true if any callback parameter or return type uses `Char`.
    pub fn needs_unicode_check(&self) -> bool {
        self.ret == Some(CScalarType::Char)
            || self
                .params
                .iter()
                .any(|p| p.kind == CCallbackParamKind::Scalar(CScalarType::Char))
    }

    /// Renders the C function-pointer parameter declaration `ret (*name)(..., void *user_data)`.
    pub fn render_c_fn_ptr_param(
        &self,
        name: &str,
        pod_structs: &[CPodStructDef],
        opaque_handles: &[COpaqueHandleDef],
    ) -> String {
        let ret_ty = match self.ret {
            Some(ty) => ty.c_type_name(),
            None => "void",
        };
        let mut arg_types: Vec<String> = self
            .params
            .iter()
            .map(|p| match p.kind {
                CCallbackParamKind::Scalar(ty) => ty.c_type_name().to_owned(),
                CCallbackParamKind::StringView => "const uint8_t *, size_t".to_owned(),
                CCallbackParamKind::PodStruct(idx) => {
                    format!("const {} *", pod_structs[idx].name)
                }
                CCallbackParamKind::OpaqueHandle(idx) => {
                    format!("const {} *", opaque_handles[idx].c_typedef)
                }
            })
            .collect();
        arg_types.push("void *user_data".to_owned());
        format!("{ret_ty} (*{name})({})", arg_types.join(", "))
    }

    /// Returns true if the callback has a `Boolean` return value that must be normalized.
    pub fn has_bool_return(&self) -> bool {
        self.ret == Some(CScalarType::Bool)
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
                "callback parameters currently support fixed-width integers, Boolean, Char, Float, Double, String views, POD value classes, and borrowed opaque handles",
            ));
        };
        params.push(CCallbackParam {
            kind: param_kind,
            is_loan,
            ssa_type: ty_id,
        });
    }
    let ret = match signature.returns.as_slice() {
        [] => None,
        [ty_id] => {
            let Some(kind) = module.type_kind(*ty_id) else {
                return Err(Err("unknown SSA return type inside callback signature"));
            };
            match kind {
                SsaTypeKind::Unit => None,
                _ => {
                    let Some(scalar) = CScalarType::from_ssa_kind(kind) else {
                        return Err(Err(
                            "callback return type currently supports Unit, fixed-width integers, Boolean, Char, Float, and Double",
                        ));
                    };
                    Some(scalar)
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
        is_callable_view,
    })
}
