//! 一个普通 class 整值父借用，在一次同步 Unit 调用中重借两个一级字段。
//! 宿主确认普通 class、活跃父借用和直接同步 Unit 调用，交付同一文件中按身份解析的声明。
//! 实参是直接的 parent.field，可带显式 &。两项权限随本次正常返回结束。
use crate::{
    Failure,
    field_values::{Field, ValueParameter},
    input::{Mode, Span, TypeClass},
};

#[derive(Clone, Copy)]
pub struct FieldDecl {
    pub field: Field,
    pub mutable: bool,
}

#[derive(Clone, Copy)]
pub struct Argument {
    /// fields 中的实例化字段身份。两个实参都经同一个父绑定访问。
    pub field: usize,
    /// 完整的 held.field，显式 & 的区间另行交付。
    pub place: Span,
    pub ampersand: Option<Span>,
}

impl Argument {
    fn access(&self) -> Span {
        self.ampersand.unwrap_or(self.place)
    }
}

#[derive(Clone)]
pub struct Input {
    pub source_len: usize,
    pub types: Vec<TypeClass>,
    /// span 指向父形参名；parameters 中的 span 则指向整个形参声明。
    pub parent: ValueParameter,
    pub fields: Vec<FieldDecl>,
    /// 形参按声明顺序排列。
    pub parameters: [ValueParameter; 2],
    /// 实参按源码求值顺序排列。
    pub arguments: [Argument; 2],
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Accepted,
    Rejected {
        code: &'static str,
        primary: Span,
        origin: Span,
        parameter: Span,
    },
}

impl Input {
    fn validate(&self, bound_parameters: [ValueParameter; 2]) -> Result<(), Failure> {
        let in_source = |s: Span| s.start < s.end && s.end <= self.source_len;
        let valid_formal = |p: ValueParameter| p.ty < self.types.len() && in_source(p.span);
        let [first, second] = self.parameters;
        if !valid_formal(self.parent)
            || !valid_formal(first)
            || !valid_formal(second)
            || first.span.end >= second.span.start
        {
            return Err(Failure::Invalid("invalid field reborrow formals"));
        }
        let mut declarations = Vec::with_capacity(self.fields.len());
        for decl in &self.fields {
            let f = decl.field;
            if f.owner >= self.types.len() || f.ty >= self.types.len() || !in_source(f.span) {
                return Err(Failure::Invalid("invalid field declaration"));
            }
            declarations.push((f.span, f.owner, decl.mutable));
        }
        // 同一声明在同一实例化类型内只能有一个字段身份，否则别名会变成不相交。
        declarations.sort_unstable();
        for pair in declarations.windows(2) {
            let (left, owner, mutable) = pair[0];
            let (right, other_owner, other_mutable) = pair[1];
            if left.end > right.start
                && (left != right || owner == other_owner || mutable != other_mutable)
            {
                return Err(Failure::Invalid(
                    "inconsistent field declaration identity or mutability",
                ));
            }
        }
        let mut previous_end = self.parent.span.end;
        for (arg, param) in self.arguments.iter().zip(bound_parameters) {
            let decl = self
                .fields
                .get(arg.field)
                .ok_or(Failure::Invalid("unknown borrowed field"))?;
            if decl.field.owner != self.parent.ty || decl.field.ty != param.ty {
                return Err(Failure::Invalid(
                    "field owner or selected parameter differs",
                ));
            }
            let name_width = self.parent.span.end - self.parent.span.start;
            let field_width = decl.field.span.end - decl.field.span.start;
            if !in_source(arg.place)
                || arg.access().start <= previous_end
                || (arg.place.end - arg.place.start).saturating_sub(name_width) <= field_width
            {
                return Err(Failure::Invalid(
                    "invalid field argument span or source order",
                ));
            }
            if let Some(marker) = arg.ampersand
                && (!in_source(marker)
                    || marker.end - marker.start != 1
                    || marker.end > arg.place.start)
            {
                return Err(Failure::Invalid("invalid field borrow marker"));
            }
            if (param.mode == Mode::Inout) != arg.ampersand.is_some() {
                return Err(Failure::Invalid(
                    "field borrow marker differs from parameter mode",
                ));
            }
            previous_end = arg.place.end;
        }
        if self.parent.mode == Mode::Own
            || !matches!(
                self.types[self.parent.ty],
                TypeClass::PureMoveOnly | TypeClass::LexicalResource
            )
            || self.parameters.iter().any(|p| {
                p.mode == Mode::Own
                    || matches!(self.types[p.ty], TypeClass::Unknown | TypeClass::Error)
            })
        {
            return Err(Failure::Unsupported(
                "requires resolved borrow or inout field arguments and a borrowed class owner",
            ));
        }
        Ok(())
    }
}

/// 位置调用按形参声明顺序绑定。
pub fn check(input: &Input) -> Result<Outcome, Failure> {
    check_with_bindings(input, [0, 1])
}

/// parameter_indices 按实参源码顺序给出所绑定形参的声明下标。
/// 验证完整输入后，按实参求值次序返回首个拒绝。
pub fn check_with_bindings(
    input: &Input,
    parameter_indices: [usize; 2],
) -> Result<Outcome, Failure> {
    let [first_parameter, second_parameter] = input.parameters;
    let bound_parameters = match parameter_indices {
        [0, 1] => input.parameters,
        [1, 0] => [second_parameter, first_parameter],
        _ => {
            return Err(Failure::Invalid(
                "invalid field reborrow parameter permutation",
            ));
        }
    };
    input.validate(bound_parameters)?;
    let first = input.arguments[0];
    for (i, (arg, param)) in input.arguments.iter().zip(bound_parameters).enumerate() {
        if param.mode == Mode::Inout
            && (input.parent.mode != Mode::Inout || !input.fields[arg.field].mutable)
        {
            return Ok(Outcome::Rejected {
                code: "L0134",
                primary: arg.access(),
                origin: input.parent.span,
                parameter: param.span,
            });
        }
        if i == 1
            && arg.field == first.field
            && (param.mode == Mode::Inout || bound_parameters[0].mode == Mode::Inout)
        {
            return Ok(Outcome::Rejected {
                code: "L0135",
                primary: arg.access(),
                origin: first.access(),
                parameter: param.span,
            });
        }
    }
    Ok(Outcome::Accepted)
}
