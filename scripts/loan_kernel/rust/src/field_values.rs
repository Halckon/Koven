//! 已初始化的单个 MoveOnly 参数在直线代码中的普通字段值用途。类型与声明均由宿主解析。
use crate::Failure;
use crate::input::{Mode, Span, TypeClass};

#[derive(Clone, Copy)]
pub struct Field {
    /// 所属的实例化类型与字段实例化后的类型，均为 types 中的索引。
    pub owner: usize,
    pub ty: usize,
    pub span: Span,
}

#[derive(Clone, Copy)]
pub struct ValueParameter {
    pub ty: usize,
    pub mode: Mode,
    pub span: Span,
}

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

impl Input {
    fn validate(&self) -> Result<(), Failure> {
        let type_exists = |ty: usize| ty < self.types.len();
        let valid_span = |s: Span| s.start < s.end && s.end <= self.source_len;
        if !type_exists(self.owner) {
            return Err(Failure::Invalid("invalid field owner type"));
        }
        for field in &self.fields {
            if !type_exists(field.owner) || !type_exists(field.ty) || !valid_span(field.span) {
                return Err(Failure::Invalid("invalid field declaration"));
            }
        }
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
        Ok(())
    }
}

/// 成功结果仅表示整值是否交付。纯 MoveOnly 的 ASAP 析构位置另需活跃性分析。
pub fn check(input: &Input) -> Result<Outcome, Failure> {
    input.validate()?;
    if !matches!(
        input.types[input.owner],
        TypeClass::PureMoveOnly | TypeClass::LexicalResource
    ) {
        return Err(Failure::Unsupported("requires a resolved MoveOnly owner"));
    }
    for usage in &input.uses {
        let parameter = input.parameters[usage.parameter];
        if parameter.mode != Mode::Own
            || matches!(
                input.types[parameter.ty],
                TypeClass::Unknown | TypeClass::Error
            )
        {
            return Err(Failure::Unsupported("requires a resolved value parameter"));
        }
    }
    let mut transferred = None;
    for usage in &input.uses {
        let parameter = input.parameters[usage.parameter].span;
        if let Some(origin) = transferred {
            return Ok(Outcome::Rejected {
                code: "L0131",
                primary: usage.span,
                origin,
                parameter,
            });
        }
        if let Some(id) = usage.field {
            let field = input.fields[id];
            if input.types[field.ty] != TypeClass::Copyable {
                return Ok(Outcome::Rejected {
                    code: "L0132",
                    primary: usage.span,
                    origin: field.span,
                    parameter,
                });
            }
        } else {
            transferred = Some(usage.span);
        }
    }
    Ok(if transferred.is_some() {
        Outcome::Transferred
    } else {
        Outcome::Retained
    })
}
