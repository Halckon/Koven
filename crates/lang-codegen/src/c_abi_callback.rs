//! Read-only synchronous borrowed callback classification for C ABI v0.5.
//!
//! Maps Koven `CallableView { signature }`
//! parameters to C `(ret (*argN_fn)(arg_types..., void *user_data), void *argN_data)`.
//! Callbacks are strictly synchronous loans: the exported function must not retain
//! the function pointer or `user_data` after returning, and exceptions/unwinds must
//! not cross the C stack frame.

use crate::ssa::model::{CallableSignature, EntityType, LoanKind, Module, SsaTypeKind};

use super::CScalarType;

/// One parameter of a C ABI callback signature.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CCallbackParam {
    /// Scalar C ABI type of this callback parameter.
    pub ty: CScalarType,
    /// True when Koven's internal callable signature expects a loan pointer (`ptr`).
    pub is_loan: bool,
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
        self.ret == Some(CScalarType::Bool) || self.params.iter().any(|p| p.ty == CScalarType::Bool)
    }

    /// Returns true if any callback parameter or return type uses `Char`.
    pub fn needs_unicode_check(&self) -> bool {
        self.ret == Some(CScalarType::Char) || self.params.iter().any(|p| p.ty == CScalarType::Char)
    }

    /// Renders the C function-pointer parameter declaration `ret (*name)(..., void *user_data)`.
    pub fn render_c_fn_ptr_param(&self, name: &str) -> String {
        let ret_ty = match self.ret {
            Some(ty) => ty.c_type_name(),
            None => "void",
        };
        let mut arg_types: Vec<&str> = self.params.iter().map(|p| p.ty.c_type_name()).collect();
        arg_types.push("void *user_data");
        format!("{ret_ty} (*{name})({})", arg_types.join(", "))
    }

    /// Returns true if the callback has a `Boolean` return value that must be normalized.
    pub fn has_bool_return(&self) -> bool {
        self.ret == Some(CScalarType::Bool)
    }
}

/// Classifies a Koven `CallableSignature` under the v0.5 read-only callback contract.
pub(crate) fn classify_callback_signature(
    module: &Module,
    signature: &CallableSignature,
    is_callable_view: bool,
) -> Result<CCallbackSignature, &'static str> {
    if signature.never_returns {
        return Err("never-returning callback signatures are excluded from C ABI");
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
                return Err(
                    "inout parameters inside read-only callback signatures are excluded from C ABI",
                );
            }
            EntityType::Place(_) => {
                return Err("place parameters inside callback signatures are excluded from C ABI");
            }
        };
        let Some(kind) = module.type_kind(ty_id) else {
            return Err("unknown SSA parameter type inside callback signature");
        };
        let Some(scalar) = CScalarType::from_ssa_kind(kind) else {
            return Err(
                "callback parameters currently support fixed-width integers, Boolean, Char, Float, and Double",
            );
        };
        params.push(CCallbackParam {
            ty: scalar,
            is_loan,
        });
    }
    let ret = match signature.returns.as_slice() {
        [] => None,
        [ty_id] => {
            let Some(kind) = module.type_kind(*ty_id) else {
                return Err("unknown SSA return type inside callback signature");
            };
            match kind {
                SsaTypeKind::Unit => None,
                _ => {
                    let Some(scalar) = CScalarType::from_ssa_kind(kind) else {
                        return Err(
                            "callback return type currently supports Unit, fixed-width integers, Boolean, Char, Float, and Double",
                        );
                    };
                    Some(scalar)
                }
            }
        }
        _ => {
            return Err(
                "multiple return values inside callback signatures are excluded from C ABI",
            );
        }
    };
    Ok(CCallbackSignature {
        params,
        ret,
        is_callable_view,
    })
}
