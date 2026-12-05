//! 完整局部解构一个值。宿主可以交付具名 Own 根，或调用、构造正常完成后的临时值。
//! 临时值仅在初始化处出现，宿主只能提交后续绑定用途。
//! 宿主确认字段与绑定的名称对应、实参和形参类型。入口资源身份由该根的字段下标唯一确定。
use crate::Failure;
use crate::input::{Span, TypeClass};

pub struct Input {
    pub source_len: usize,
    /// 解构前至多一次整根交付的实参区间，Copy 也保留。
    pub prior_handoff: Option<Span>,
    pub initializer: Span,
    pub copy: bool,
    /// 主构造器顺序的字段声明区间与实例化类型能力。
    pub fields: Vec<(Span, TypeClass)>,
    /// 按模式书写顺序列出的字段下标。
    pub bindings: Vec<usize>,
    pub uses: Vec<ValueUse>,
}

#[derive(Clone, Copy, Debug)]
pub struct ValueUse {
    /// None 检查源根（整值或一级字段读取），Some 检查接收该字段的局部绑定。
    pub field: Option<usize>,
    /// 整值或绑定使用名称区间，读取源根字段时仅指向成员名。
    pub span: Span,
    pub parameter: Span,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 仅记录词法资源。每项按原字段身份交付给调用，或在退出时由绑定析构。
    Accepted {
        handoffs: Vec<(usize, Span)>,
        drops: Vec<usize>,
    },
    /// 首个 L0131，附本次使用和先前移动。仅调用处的错误带所选形参声明。
    Rejected {
        primary: Span,
        origin: Span,
        parameter: Option<Span>,
    },
}

impl Input {
    fn validate(&self) -> Result<(), Failure> {
        let valid = |s: Span| s.start < s.end && s.end <= self.source_len;
        if !valid(self.initializer) {
            return Err(Failure::Invalid("invalid destructuring initializer"));
        }
        if self
            .prior_handoff
            .is_some_and(|span| !valid(span) || span.end > self.initializer.start)
        {
            return Err(Failure::Invalid("invalid prior whole-root argument"));
        }
        if self.fields.is_empty() || self.bindings.len() != self.fields.len() {
            return Err(Failure::Invalid("requires a complete nonempty pattern"));
        }
        let mut seen = vec![false; self.fields.len()];
        for &field in &self.bindings {
            if field >= seen.len() || seen[field] {
                return Err(Failure::Invalid("unknown or repeated destructuring field"));
            }
            seen[field] = true;
        }
        let mut previous_end = 0;
        let mut copy = true;
        for &(span, class) in &self.fields {
            if !valid(span) || span.start < previous_end {
                return Err(Failure::Invalid("invalid field span or declaration order"));
            }
            previous_end = span.end;
            match class {
                TypeClass::Copyable => {}
                TypeClass::PureMoveOnly | TypeClass::LexicalResource => copy = false,
                TypeClass::Unknown | TypeClass::Error => {
                    return Err(Failure::Unsupported("unresolved destructuring field"));
                }
            }
        }
        if copy != self.copy {
            return Err(Failure::Invalid("mode disagrees with field copyability"));
        }
        previous_end = self.initializer.end;
        for usage in &self.uses {
            if usage.field.is_some_and(|id| id >= self.fields.len()) {
                return Err(Failure::Invalid("unknown destructuring binding"));
            }
            if !valid(usage.span) || usage.span.start < previous_end || !valid(usage.parameter) {
                return Err(Failure::Invalid("invalid call span or source order"));
            }
            previous_end = usage.span.end;
        }
        Ok(())
    }
}

/// 校验整个输入后，仅在根仍可用时一次建立全部绑定，不创建新资源。
pub fn check(input: &Input) -> Result<Outcome, Failure> {
    input.validate()?;
    if let Some(origin) = input.prior_handoff
        && !input.copy
    {
        return Ok(Outcome::Rejected {
            primary: input.initializer,
            origin,
            parameter: None,
        });
    }
    let mut moved = vec![None; input.fields.len()];
    let mut handoffs = Vec::new();
    for usage in &input.uses {
        let rejected = |origin| Outcome::Rejected {
            primary: usage.span,
            origin,
            parameter: Some(usage.parameter),
        };
        let Some(id) = usage.field else {
            if !input.copy {
                return Ok(rejected(input.initializer));
            }
            continue;
        };
        let class = input.fields[id].1;
        if class == TypeClass::Copyable {
            continue;
        }
        if let Some(origin) = moved[id] {
            return Ok(rejected(origin));
        }
        moved[id] = Some(usage.span);
        if class == TypeClass::LexicalResource {
            handoffs.push((id, usage.span));
        }
    }
    let drops = input
        .bindings
        .iter()
        .rev()
        .copied()
        .filter(|&id| input.fields[id].1 == TypeClass::LexicalResource && moved[id].is_none())
        .collect();
    Ok(Outcome::Accepted { handoffs, drops })
}
