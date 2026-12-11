//! 已初始化的单个 MoveOnly 参数在直线代码中的普通字段值用途。类型与声明均由宿主解析。
use crate::Failure;
pub use crate::input::ValueParameter;
use crate::input::{Mode, Span, TypeClass};

pub use crate::input::Field;

#[derive(Clone, Copy)]
pub struct ValueUse {
    /// None 表示整值，Some 指向已解析的一级字段声明。
    pub field: Option<usize>,
    pub parameter: usize,
    pub span: Span,
}

pub struct Input {
    pub source_len: usize,
    pub types: Vec<TypeClass>,
    pub owner: usize,
    pub fields: Vec<Field>,
    pub parameters: Vec<ValueParameter>,
    pub uses: Vec<ValueUse>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Retained,
    Transferred,
    Rejected {
        code: &'static str,
        primary: Span,
        /// L0132 指向字段声明，L0131 指向该根已交付的位置。
        origin: Span,
        parameter: Span,
    },
}

/// 一次被拒绝的值用途。origin 对 L0131 指向首次整值交付，对 L0132 指向字段声明。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rejection {
    pub code: &'static str,
    pub primary: Span,
    pub origin: Span,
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
        let (code, origin) = if let Some(origin) = *transferred {
            ("L0131", origin)
        } else if let Some(id) = usage.field {
            let field = self.fields[id];
            if self.types[field.ty] == TypeClass::Copyable {
                return None;
            }
            // 非法的部分移出不消费根，后续整值交付仍可成功。
            ("L0132", field.span)
        } else {
            *transferred = Some(usage.span);
            return None;
        };
        Some(Rejection {
            code,
            primary: usage.span,
            origin,
            parameter: self.parameters[usage.parameter].span,
        })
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
