//! 将内核拒绝映射回同一份源码中的主区间、来源和所选形参。
use super::{Projection, field_name};
use koven_offline_kernel::{
    input::{Argument, Op, Span},
    ownership::{LinearRejection, linear_diagnostics},
};

#[derive(Debug)]
pub(crate) struct LocatedRejection {
    pub(crate) rejection: LinearRejection,
    pub(crate) primary: Span,
    pub(crate) origin: Option<Span>,
    pub(crate) parameter: Option<Span>,
}

impl Projection {
    /// 内核保留完整操作数。前端区分求值的名字、建立借用的标记和声明。
    pub(crate) fn diagnostics(&self) -> Result<Vec<LocatedRejection>, String> {
        let mut result = Vec::new();
        for rejection in linear_diagnostics(&self.input).map_err(|e| format!("{e:?}"))? {
            let op = &self.input.blocks[0].statements[rejection.statement].op;
            let formal = |callee: usize, arguments: &[Argument]| {
                let index = arguments
                    .iter()
                    .position(|arg| arg.local == rejection.local && arg.span == rejection.span)
                    .ok_or("missing rejected call argument")?;
                self.parameters
                    .get(callee)
                    .and_then(|sites| sites.get(index))
                    .copied()
                    .ok_or("missing selected parameter")
            };
            let (mut primary, parameter) = match op {
                Op::CallUnit {
                    callee, arguments, ..
                } => (rejection.span, Some(formal(*callee, arguments)?)),
                Op::CallSharedFieldOwn {
                    callee, arguments, ..
                } => {
                    let primary = if rejection.code == "LOAN_UNAVAILABLE" {
                        field_name(&self.fields, rejection.local, rejection.span)
                            .ok_or("missing unique field name for rejected read")?
                    } else {
                        rejection.span
                    };
                    (primary, Some(formal(*callee, arguments)?))
                }
                _ => (rejection.span, None),
            };
            let mut origin = rejection.prior_move.or(rejection.conflict);
            for site in &self.exclusive {
                if rejection.span == site.operand {
                    primary = if rejection.code == "LOAN_UNAVAILABLE" {
                        site.name
                    } else {
                        site.marker
                    };
                    if rejection.code == "LOAN_IMMUTABLE" {
                        origin = Some(site.declaration);
                    }
                }
                if rejection.conflict == Some(site.operand) {
                    origin = Some(site.marker);
                }
            }
            result.push(LocatedRejection {
                origin,
                rejection,
                primary,
                parameter,
            });
        }
        Ok(result)
    }
}
