//! 已初始化的单个 MoveOnly 参数在直线代码中的普通字段值用途。类型与声明均由宿主解析。
use crate::Failure;
pub use crate::input::ValueParameter;
use crate::input::{Mode, Span, TypeClass};

pub use crate::input::Field;

/// 一次对值的用途：整值或一级字段交给 Own 形参。
#[derive(Clone, Copy)]
pub struct ValueUse {
    /// None 表示整值，Some 指向已解析的一级字段声明。
    pub field: Option<usize>,
    /// 所交付值对应的形参，下标指向 `Input::parameters`。
    pub parameter: usize,
    /// 该用途在源码中的操作数区间。
    pub span: Span,
}

/// 单个 MoveOnly 根在直线代码中的全部值用途。
pub struct Input {
    /// 输入源的字节长度，所有区间须落在其内。
    pub source_len: usize,
    /// 类型表，类型下标均指向这里。
    pub types: Vec<TypeClass>,
    /// 被使用的根的类型，下标指向 `types`。
    pub owner: usize,
    /// 已解析的一级字段声明表，`ValueUse::field` 指向这里。
    pub fields: Vec<Field>,
    /// 已选中的值形参，`ValueUse::parameter` 指向这里。
    pub parameters: Vec<ValueParameter>,
    /// 按源码顺序排列的值用途。
    pub uses: Vec<ValueUse>,
}

/// 字段值用途的检查结果。
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 根保留，没有整值交付。
    Retained,
    /// 根被整值交付给调用。
    Transferred,
    /// 首个被拒绝的值用途。
    Rejected {
        /// 诊断码：L0131 为根已交付后再使用，L0132 为部分移出移动专属字段。
        code: &'static str,
        /// 被拒用途的操作数区间。
        primary: Span,
        /// L0132 指向字段声明，L0131 指向该根已交付的位置。
        origin: Span,
        /// 被拒用途所选形参的声明区间。
        parameter: Span,
    },
}

/// 一次被拒绝的值用途。origin 对 L0131 指向首次整值交付，对 L0132 指向字段声明。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rejection {
    /// 诊断码，见 [`Outcome::Rejected`]。
    pub code: &'static str,
    /// 被拒用途的操作数区间。
    pub primary: Span,
    /// 起因位置，见本结构体说明。
    pub origin: Span,
    /// 被拒用途所选形参的声明区间。
    pub parameter: Span,
}

impl Input {
    fn validate(&self) -> Result<(), Failure> {
        let type_exists = |ty: usize| ty < self.types.len();
        let valid_span = |s: Span| s.start < s.end && s.end <= self.source_len;
        if !type_exists(self.owner) {
            return Err(Failure::Invalid("invalid field owner type"));
        }
        crate::input::validate_field_table(
            self.source_len,
            self.types.len(),
            crate::input::DuplicateFields::Reject,
            self.fields.iter().map(|&field| (field, None::<bool>)),
        )
        .map_err(Failure::Invalid)?;
        for param in &self.parameters {
            if !type_exists(param.ty) || !valid_span(param.span) {
                return Err(Failure::Invalid("invalid value parameter declaration"));
            }
        }
        let mut previous_end = 0;
        for usage in &self.uses {
            if !valid_span(usage.span) || usage.span.start < previous_end {
                return Err(Failure::Invalid(
                    "invalid value operand span or source order",
                ));
            }
            previous_end = usage.span.end;
            let param = self
                .parameters
                .get(usage.parameter)
                .ok_or(Failure::Invalid("invalid selected parameter"))?;
            let ty = match usage.field {
                Some(id) => {
                    let field = self
                        .fields
                        .get(id)
                        .ok_or(Failure::Invalid("invalid field identity"))?;
                    if field.owner != self.owner {
                        return Err(Failure::Invalid(
                            "field belongs to a different instantiated owner",
                        ));
                    }
                    field.ty
                }
                None => self.owner,
            };
            if param.ty != ty {
                return Err(Failure::Invalid(
                    "value type differs from selected parameter",
                ));
            }
        }
        if !matches!(
            self.types[self.owner],
            TypeClass::PureMoveOnly | TypeClass::LexicalResource
        ) {
            return Err(Failure::Unsupported("requires a resolved MoveOnly owner"));
        }
        for usage in &self.uses {
            let parameter = self.parameters[usage.parameter];
            if parameter.mode != Mode::Own
                || matches!(
                    self.types[parameter.ty],
                    TypeClass::Unknown | TypeClass::Error
                )
            {
                return Err(Failure::Unsupported("requires a resolved value parameter"));
            }
        }
        Ok(())
    }

    fn rejection(&self, usage: &ValueUse, transferred: &mut Option<Span>) -> Option<Rejection> {
        let field_info = usage.field.map(|id| {
            let field = self.fields[id];
            (self.types[field.ty], field.span)
        });
        let (code, origin) = match step_field_value_use(field_info, usage.span, transferred)? {
            FieldValueConflict::AlreadyTransferred(origin) => ("L0131", origin),
            FieldValueConflict::PartialMove(origin) => ("L0132", origin),
        };
        Some(Rejection {
            code,
            primary: usage.span,
            origin,
            parameter: self.parameters[usage.parameter].span,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldValueConflict {
    AlreadyTransferred(Span),
    PartialMove(Span),
}

pub(crate) fn step_field_value_use(
    field_info: Option<(TypeClass, Span)>,
    usage_span: Span,
    transferred: &mut Option<Span>,
) -> Option<FieldValueConflict> {
    if let Some(origin) = *transferred {
        Some(FieldValueConflict::AlreadyTransferred(origin))
    } else if let Some((field_ty, field_span)) = field_info {
        if field_ty == TypeClass::Copyable {
            None
        } else {
            // 非法的部分移出不消费根，后续整值交付仍可成功。
            Some(FieldValueConflict::PartialMove(field_span))
        }
    } else {
        *transferred = Some(usage_span);
        None
    }
}

/// 先核验整份输入，再按源码求值顺序逐项返回拒绝。失败的重复交付保留第一次移动的位置。
pub fn diagnostics(input: &Input) -> Result<impl Iterator<Item = Rejection> + '_, Failure> {
    input.validate()?;
    let mut transferred = None;
    Ok(input
        .uses
        .iter()
        .filter_map(move |usage| input.rejection(usage, &mut transferred)))
}

/// 只报告首错。成功结果仅表示整值是否交付。纯 MoveOnly 的 ASAP 析构位置另需活跃性分析。
pub fn check(input: &Input) -> Result<Outcome, Failure> {
    input.validate()?;
    let mut transferred = None;
    for usage in &input.uses {
        if let Some(Rejection {
            code,
            primary,
            origin,
            parameter,
        }) = input.rejection(usage, &mut transferred)
        {
            return Ok(Outcome::Rejected {
                code,
                primary,
                origin,
                parameter,
            });
        }
    }
    Ok(if transferred.is_some() {
        Outcome::Transferred
    } else {
        Outcome::Retained
    })
}

#[cfg(kani)]
#[path = "field_values_kani.rs"]
mod kani_proofs;
