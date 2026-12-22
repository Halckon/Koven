//! 完整局部解构一个值。宿主可以交付具名 Own 根，或调用、构造正常完成后的临时值。
//! 临时值仅在初始化处出现，宿主只能提交后续绑定用途。
//! 宿主确认字段与绑定的名称对应、实参和形参类型。入口资源身份由该根的字段下标唯一确定。
use crate::Failure;
use crate::input::{Span, TypeClass};

/// 一次完整局部解构的输入。
pub struct Input {
    /// 输入源的字节长度，所有区间须落在其内。
    pub source_len: usize,
    /// 解构前至多一次整根交付的实参区间，Copy 也保留。
    pub prior_handoff: Option<Span>,
    /// 初始化表达式在源码中的区间。
    pub initializer: Span,
    /// 根是否可复制：所有字段均为 Copyable 时为真，须与 `fields` 一致。
    pub copy: bool,
    /// 主构造器顺序的字段声明区间与实例化类型能力。
    pub fields: Vec<(Span, TypeClass)>,
    /// 按模式书写顺序列出的字段下标。
    pub bindings: Vec<usize>,
    /// 各用途，按源码顺序排列，均位于初始化表达式之后。
    pub uses: Vec<ValueUse>,
}

/// 解构之后对根或绑定的一次用途。
#[derive(Clone, Copy, Debug)]
pub struct ValueUse {
    /// None 检查源根（整值或一级字段读取），Some 检查接收该字段的局部绑定。
    pub field: Option<usize>,
    /// 整值或绑定使用名称区间，读取源根字段时仅指向成员名。
    pub span: Span,
    /// 所选调用形参的声明区间。
    pub parameter: Span,
}

/// 解构的检查结果。
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 仅记录词法资源。每项按原字段身份交付给调用，或在退出时由绑定析构。
    Accepted {
        /// 需要交付给调用的词法资源字段：字段下标与交付处的区间。
        handoffs: Vec<(usize, Span)>,
        /// 退出时需要由绑定析构的字段下标，按析构顺序排列。
        drops: Vec<usize>,
    },
    /// 首个 L0131，附本次使用和先前移动。仅调用处的错误带所选形参声明。
    Rejected {
        /// 被拒用途的区间。
        primary: Span,
        /// 起因位置：先前整根交付，或该字段先前被移动的位置。
        origin: Span,
        /// 调用处所选形参的声明区间；其余位置为 `None`。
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UseStep {
    Skip,
    Handoff(usize),
    RejectRoot,
    RejectField(Span),
}

pub(crate) fn step_destructure_use(
    copy: bool,
    field: Option<usize>,
    class: Option<TypeClass>,
    moved: &mut [Option<Span>],
    at: Span,
) -> UseStep {
    let Some(id) = field else {
        return if copy {
            UseStep::Skip
        } else {
            UseStep::RejectRoot
        };
    };
    let Some(class) = class else {
        return UseStep::Skip;
    };
    if class == TypeClass::Copyable {
        return UseStep::Skip;
    }
    if let Some(origin) = moved[id] {
        return UseStep::RejectField(origin);
    }
    moved[id] = Some(at);
    if class == TypeClass::LexicalResource {
        UseStep::Handoff(id)
    } else {
        UseStep::Skip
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
        let class = usage.field.map(|id| input.fields[id].1);
        match step_destructure_use(input.copy, usage.field, class, &mut moved, usage.span) {
            UseStep::Skip => {}
            UseStep::Handoff(id) => handoffs.push((id, usage.span)),
            UseStep::RejectRoot => return Ok(rejected(input.initializer)),
            UseStep::RejectField(origin) => return Ok(rejected(origin)),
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

#[cfg(kani)]
#[path = "destructure_kani.rs"]
mod kani_proofs;
