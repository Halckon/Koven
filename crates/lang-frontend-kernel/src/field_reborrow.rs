//! 一次直接同步 Unit 调用中，从同一个普通 class 根借用一级字段。
//! 宿主确认根是活跃父借用或已初始化的局部所有者，交付同一文件中按身份解析的声明。
//! 实参是直接的 root.field，可带显式 &。各项权限随本次正常返回结束。
use crate::{
    Failure,
    input::{Field, Mode, Span, TypeClass, ValueParameter},
};

/// 一个已解析的一级字段声明及其可写性。
#[derive(Clone, Copy)]
pub struct FieldDecl {
    /// 字段身份：所属类型、字段类型与声明区间。
    pub field: Field,
    /// 字段是否可写（`var`）。
    pub mutable: bool,
}

/// span 指向根绑定名称。局部所有者的字段写权限由字段声明决定。
#[derive(Clone, Copy)]
pub enum Root {
    /// 根是形参所持的活跃父借用，权限受该形参的传递模式约束。
    ParentLoan(ValueParameter),
    /// 根是本函数已初始化的局部所有者。
    LocalOwner {
        /// 根类型，下标指向 `Input::types`。
        ty: usize,
        /// 根绑定名称在源码中的区间。
        span: Span,
    },
}

impl Root {
    fn binding(self) -> (usize, Span, Option<Mode>) {
        match self {
            Self::ParentLoan(p) => (p.ty, p.span, Some(p.mode)),
            Self::LocalOwner { ty, span } => (ty, span, None),
        }
    }
}

/// 调用中的一个字段实参，形如 `root.field`，可带显式 `&`。
#[derive(Clone, Copy)]
pub struct Argument {
    /// fields 中的实例化字段身份。所有实参都经同一个根绑定访问。
    pub field: usize,
    /// 完整的 root.field，显式 & 的区间另行交付。
    pub place: Span,
    /// 显式 `&` 在源码中的区间，没有则为 `None`。
    pub ampersand: Option<Span>,
}

impl Argument {
    fn access(&self) -> Span {
        self.ampersand.unwrap_or(self.place)
    }
}

/// 一次非空调用。宿主在编译期选定实参数量，原双实参矩阵沿用默认值。
#[derive(Clone)]
pub struct Input<const N: usize = 2> {
    /// 输入源的字节长度，所有区间须落在其内。
    pub source_len: usize,
    /// 类型表，类型下标均指向这里。
    pub types: Vec<TypeClass>,
    /// 被借用字段所属的根。
    pub root: Root,
    /// 已解析的一级字段声明表，`Argument::field` 指向这里。
    pub fields: Vec<FieldDecl>,
    /// 形参按声明顺序排列，span 指向整个形参声明。
    pub parameters: [ValueParameter; N],
    /// 实参按源码求值顺序排列。
    pub arguments: [Argument; N],
}

/// 字段重借的检查结果。
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 所有实参均被接受。
    Accepted,
    /// 首个被拒绝的字段访问。
    Rejected {
        /// 诊断码：L0134 为不可写字段的 Inout 借用，L0135 为与先前成功借用冲突。
        code: &'static str,
        /// 被拒实参的访问区间（带 `&` 时为 `&` 起，否则为 `root.field`）。
        primary: Span,
        /// 起因位置：L0134 指向根绑定名称，L0135 指向先前成功的借用。
        origin: Span,
        /// 被拒实参所绑定形参的声明区间。
        parameter: Span,
    },
}

impl<const N: usize> Input<N> {
    fn validate(&self, indices: &[usize; N]) -> Result<(), Failure> {
        let mut seen = [false; N];
        for &index in indices {
            if index >= N || seen[index] {
                return Err(Failure::Invalid(
                    "invalid field reborrow parameter permutation",
                ));
            }
            seen[index] = true;
        }
        let in_source = |s: Span| s.start < s.end && s.end <= self.source_len;
        let valid_formal = |p: ValueParameter| p.ty < self.types.len() && in_source(p.span);
        let (root_ty, root_span, parent_mode) = self.root.binding();
        if root_ty >= self.types.len()
            || !in_source(root_span)
            || N == 0
            || !self.parameters.iter().copied().all(valid_formal)
            || self
                .parameters
                .windows(2)
                .any(|p| p[0].span.end >= p[1].span.start)
        {
            return Err(Failure::Invalid("invalid field reborrow formals"));
        }
        crate::input::validate_field_table(
            self.source_len,
            self.types.len(),
            crate::input::DuplicateFields::Reject,
            self.fields
                .iter()
                .map(|decl| (decl.field, Some(decl.mutable))),
        )
        .map_err(Failure::Invalid)?;
        let mut previous_end = root_span.end;
        for (arg, &index) in self.arguments.iter().zip(indices) {
            let param = self.parameters[index];
            let decl = self
                .fields
                .get(arg.field)
                .ok_or(Failure::Invalid("unknown borrowed field"))?;
            if decl.field.owner != root_ty || decl.field.ty != param.ty {
                return Err(Failure::Invalid(
                    "field owner or selected parameter differs",
                ));
            }
            valid_argument_spans(
                self.source_len,
                root_span,
                decl.field.span,
                previous_end,
                arg,
                param.mode,
            )?;
            previous_end = arg.place.end;
        }
        if parent_mode == Some(Mode::Own)
            || !matches!(
                self.types[root_ty],
                TypeClass::PureMoveOnly | TypeClass::LexicalResource
            )
            || self.parameters.iter().any(|p| {
                p.mode == Mode::Own
                    || matches!(self.types[p.ty], TypeClass::Unknown | TypeClass::Error)
            })
        {
            return Err(Failure::Unsupported(
                "requires resolved borrow or inout field arguments and a borrowed or local class owner",
            ));
        }
        Ok(())
    }
}

/// 位置调用按形参声明顺序绑定。
pub fn check<const N: usize>(input: &Input<N>) -> Result<Outcome, Failure> {
    check_with_bindings(input, std::array::from_fn(|i| i))
}

/// parameter_indices 按实参源码顺序给出所绑定形参的声明下标。
/// 验证完整输入后，按实参求值次序返回首个拒绝。
pub fn check_with_bindings<const N: usize>(
    input: &Input<N>,
    parameter_indices: [usize; N],
) -> Result<Outcome, Failure> {
    Ok(match diagnostics(input, parameter_indices)?.next() {
        None => Outcome::Accepted,
        Some(Rejection {
            code,
            primary,
            origin,
            parameter,
        }) => Outcome::Rejected {
            code,
            primary,
            origin,
            parameter,
        },
    })
}

/// 一次被拒绝的字段访问。L0134 的起因指向根绑定，L0135 指向先前成功的借用位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rejection {
    /// 诊断码，见 [`Outcome::Rejected`]。
    pub code: &'static str,
    /// 被拒实参的访问区间。
    pub primary: Span,
    /// 起因位置：L0134 指向根绑定名称，L0135 指向先前成功的借用。
    pub origin: Span,
    /// 被拒实参所绑定形参的声明区间。
    pub parameter: Span,
}

fn valid_argument_spans(
    source_len: usize,
    root_span: Span,
    field_span: Span,
    previous_end: usize,
    arg: &Argument,
    param_mode: Mode,
) -> Result<(), Failure> {
    let in_source = |s: Span| s.start < s.end && s.end <= source_len;
    let name_width = root_span.end - root_span.start;
    let field_width = field_span.end - field_span.start;
    if !in_source(arg.place)
        || arg.access().start <= previous_end
        || (arg.place.end - arg.place.start).saturating_sub(name_width) <= field_width
    {
        return Err(Failure::Invalid(
            "invalid field argument span or source order",
        ));
    }
    if let Some(marker) = arg.ampersand
        && (!in_source(marker) || marker.end - marker.start != 1 || marker.end > arg.place.start)
    {
        return Err(Failure::Invalid("invalid field borrow marker"));
    }
    if (param_mode == Mode::Inout) != arg.ampersand.is_some() {
        return Err(Failure::Invalid(
            "field borrow marker differs from parameter mode",
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConflictKind {
    UnwritableInout,
    ConflictingBorrow,
}

impl ConflictKind {
    const fn code(self) -> &'static str {
        match self {
            Self::UnwritableInout => "L0134",
            Self::ConflictingBorrow => "L0135",
        }
    }
}

fn step_field_access(
    parent_mode: Option<Mode>,
    root_span: Span,
    field_mutable: bool,
    param_mode: Mode,
    access: Span,
    granted: &mut Option<(Mode, Span)>,
) -> Option<(ConflictKind, Span)> {
    if param_mode == Mode::Inout && (parent_mode == Some(Mode::Shared) || !field_mutable) {
        Some((ConflictKind::UnwritableInout, root_span))
    } else if let Some((mode, origin)) = *granted
        && (param_mode == Mode::Inout || mode == Mode::Inout)
    {
        Some((ConflictKind::ConflictingBorrow, origin))
    } else {
        granted.get_or_insert((param_mode, access));
        None
    }
}

/// 全部实参通过结构校验后，按源码顺序报告拒绝。失败的访问不建立借用。
pub fn diagnostics<const N: usize>(
    input: &Input<N>,
    parameter_indices: [usize; N],
) -> Result<impl Iterator<Item = Rejection> + '_, Failure> {
    input.validate(&parameter_indices)?;
    let (_, root_span, parent_mode) = input.root.binding();
    // 调用结束前没有释放。每个字段只需保留最早成功的访问，后续共享不能覆盖它。
    let mut granted: Vec<Option<(Mode, Span)>> = vec![None; input.fields.len()];
    Ok(input
        .arguments
        .iter()
        .copied()
        .zip(parameter_indices)
        .filter_map(move |(arg, index)| {
            let param = input.parameters[index];
            let (kind, origin) = step_field_access(
                parent_mode,
                root_span,
                input.fields[arg.field].mutable,
                param.mode,
                arg.access(),
                &mut granted[arg.field],
            )?;
            Some(Rejection {
                code: kind.code(),
                primary: arg.access(),
                origin,
                parameter: param.span,
            })
        }))
}

#[cfg(kani)]
#[path = "field_reborrow_kani.rs"]
mod kani_proofs;
