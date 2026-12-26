//! 结构检查覆盖完整输入，可达拓扑序供后续分析合流使用。
use crate::Failure;
use crate::input::{
    Argument, BlockId, Edge, Field, FieldPlace, Input, Local, Mode, Op, Root, Span, TypeClass,
};
use std::collections::VecDeque;

/// 已通过结构校验的输入，附带可达块的拓扑序，只能由 [`validate`] 构造。
#[derive(Debug)]
pub struct Validated {
    input: Input,
    order: Vec<BlockId>,
}

impl Validated {
    /// 校验过的输入。
    pub fn input(&self) -> &Input {
        &self.input
    }

    /// 可达块的拓扑序，每个块排在其全部前驱之后。
    pub fn order(&self) -> &[BlockId] {
        &self.order
    }
}

impl Edge {
    /// 按声明顺序返回不同的后继，合并指向同一块的分支边。
    pub fn successors(self) -> impl Iterator<Item = BlockId> {
        match self {
            Self::Return => [None, None],
            Self::Goto(target) => [Some(target), None],
            Self::Branch(left, right) => [Some(left), (right != left).then_some(right)],
        }
        .into_iter()
        .flatten()
    }
}

/// 求可达块的入口不动点。None 表示尚未到达，首次到达和合流变化都要传播。
pub(crate) fn flow_entries<S: Clone>(
    input: &Input,
    entry: S,
    transfer: impl FnMut(BlockId, &mut S) -> Result<(), Failure>,
    merge: impl FnMut(&mut Option<S>, &S) -> bool,
) -> Result<Vec<Option<S>>, Failure> {
    entries_along(input, entry, transfer, merge, &[])
}

fn entries_along<S: Clone>(
    input: &Input,
    entry: S,
    mut transfer: impl FnMut(BlockId, &mut S) -> Result<(), Failure>,
    mut merge: impl FnMut(&mut Option<S>, &S) -> bool,
    skipped: &[(BlockId, BlockId)],
) -> Result<Vec<Option<S>>, Failure> {
    let mut incoming = vec![None; input.blocks.len()];
    incoming[input.entry] = Some(entry);
    let mut pending = VecDeque::from([input.entry]);
    let mut queued = vec![false; input.blocks.len()];
    queued[input.entry] = true;
    while let Some(id) = pending.pop_front() {
        queued[id] = false;
        let mut state = incoming[id].clone().expect("只有已收到入口状态的块才入队");
        transfer(id, &mut state)?;
        for successor in input.blocks[id].edge.successors() {
            if skipped.contains(&(id, successor)) {
                continue;
            }
            if merge(&mut incoming[successor], &state) && !queued[successor] {
                queued[successor] = true;
                pending.push_back(successor);
            }
        }
    }
    Ok(incoming)
}

fn validate_span(span: Span, source_len: usize) -> Result<(), Failure> {
    if span.start > span.end || span.end > source_len {
        return Err(Failure::Invalid("invalid source span"));
    }
    Ok(())
}

/// 确认元素指向顺序容器根（或写入路径上的字段链根）。返回操作数覆盖的末端，包含显式 `&` 后面的根名。
fn validate_element(
    arg: &Argument,
    root: TypeClass,
    allow_marker: bool,
    allow_field: bool,
) -> Result<usize, Failure> {
    if (!allow_field && arg.field.is_some()) || arg.receiver || root == TypeClass::Copyable {
        return Err(Failure::Invalid("元素需要顺序容器根"));
    }
    let Some(name) = arg.name else {
        return Ok(arg.span.end);
    };
    // 允许 (xs)[i] 中的根名，显式 & 的诊断区间则只覆盖标记自身。
    let inside = arg.span.start <= name.start && name.end < arg.span.end;
    let marked = allow_marker && arg.span.end <= name.start;
    if name.start >= name.end || (!inside && !marked) {
        return Err(Failure::Invalid("元素操作数的根名区间无效"));
    }
    Ok(arg.span.end.max(name.end))
}

fn validate_call(
    input: &Input,
    callee: usize,
    args: &[Argument],
    span: Span,
    borrowed_field: Option<&Field>,
) -> Result<(), Failure> {
    let params = input
        .callees
        .get(callee)
        .ok_or(Failure::Invalid("invalid callee"))?;
    if params.len() != args.len() {
        return Err(Failure::Invalid(
            "call argument count differs from signature",
        ));
    }
    if let Some(field) = borrowed_field {
        validate_span(field.span, input.source_len)?;
        if field.span.start == field.span.end
            || field.owner >= input.types.len()
            || field.ty >= input.types.len()
        {
            return Err(Failure::Invalid("invalid projected field declaration"));
        }
        let valid_modes = match params.as_slice() {
            [a, b] => matches!(
                (a.mode, b.mode),
                (Mode::Shared, Mode::Own) | (Mode::Own, Mode::Shared)
            ),
            _ => false,
        };
        if !valid_modes {
            return Err(Failure::Invalid(
                "projected call requires a shared field and an owned root",
            ));
        }
    }
    let mut previous_end = span.start;
    for (index, (param, arg)) in params.iter().zip(args).enumerate() {
        if arg.receiver && (index != 0 || param.mode != Mode::Inout || arg.field.is_some()) {
            return Err(Failure::Invalid(
                "a handle receiver is the whole first inout argument",
            ));
        }
        let local = input
            .locals
            .get(arg.local)
            .ok_or(Failure::Invalid("invalid argument local"))?;
        let operand_end = if arg.element.is_some() {
            if borrowed_field.is_some() {
                return Err(Failure::Invalid("字段专用调用不接受元素实参"));
            }
            if param.mode == Mode::Own && arg.name.is_none() {
                return Err(Failure::Invalid("元素移出实参缺失容器根名"));
            }
            validate_element(arg, input.types[local.ty], param.mode == Mode::Inout, false)?
        } else {
            arg.span.end
        };
        let ty = if let Some(FieldPlace { field, .. }) = arg.field {
            if borrowed_field.is_some() {
                return Err(Failure::Invalid("字段专用调用只允许单独指定所借字段"));
            }
            // Own 传递一级字段时，只有可复制字段能成功。移出尝试须标在字段名处。
            if param.mode == Mode::Own
                && input.types[param.ty] != TypeClass::Copyable
                && (!matches!(
                    input.types[param.ty],
                    TypeClass::PureMoveOnly | TypeClass::LexicalResource
                ) || input.types[local.ty] == TypeClass::Copyable
                    || arg.name != Some(arg.span))
            {
                return Err(Failure::Invalid("移出字段需要移动专属根、字段及其名称区间"));
            }
            if field.owner != local.ty {
                return Err(Failure::Invalid(
                    "projected field belongs to a different owner type",
                ));
            }
            field.ty
        } else if param.mode == Mode::Shared
            && let Some(field) = borrowed_field
        {
            if local.ty != field.owner {
                return Err(Failure::Invalid(
                    "projected field belongs to a different owner type",
                ));
            }
            field.ty
        } else {
            local.ty
        };
        if ty != param.ty {
            return Err(Failure::Invalid("argument type differs from parameter"));
        }
        if arg.span.start < previous_end || arg.span.start >= arg.span.end || operand_end > span.end
        {
            return Err(Failure::Invalid("invalid argument span or source order"));
        }
        previous_end = operand_end;
    }
    Ok(())
}

/// 写入可以替换字段、容器元素或 Copyable 根整值。移动专属整根由 ReplaceFresh/ReplaceFrom 表达。
fn validate_write(input: &Input, place: Argument, span: Span) -> Result<(), Failure> {
    let local = input
        .locals
        .get(place.local)
        .ok_or(Failure::Invalid("invalid write local"))?;
    if place.element.is_some() {
        if let Some(FieldPlace { field, .. }) = place.field
            && field.owner != local.ty
        {
            return Err(Failure::Invalid(
                "written field belongs to a different owner type",
            ));
        }
        validate_element(&place, input.types[local.ty], false, true)?;
    } else if let Some(FieldPlace { field, .. }) = place.field {
        if field.owner != local.ty {
            return Err(Failure::Invalid(
                "written field belongs to a different owner type",
            ));
        }
    } else if input.types[local.ty] != TypeClass::Copyable {
        return Err(Failure::Invalid(
            "a whole-value write targets a Copyable root",
        ));
    }
    if place.receiver
        || place.span.start < span.start
        || place.span.start >= place.span.end
        || place.span.end > span.end
    {
        return Err(Failure::Invalid("invalid write span or receiver flag"));
    }
    Ok(())
}

/// 分量移出：字段属于根的类型，区间落在语句内，不带 receiver 标志。
fn validate_component(input: &Input, place: Argument, span: Span) -> Result<(), Failure> {
    let local = input
        .locals
        .get(place.local)
        .ok_or(Failure::Invalid("invalid component local"))?;
    if place
        .field
        .is_some_and(|FieldPlace { field, .. }| field.owner != local.ty)
    {
        return Err(Failure::Invalid(
            "moved component belongs to a different owner type",
        ));
    }
    if place.element.is_some()
        || place.receiver
        || place.span.start < span.start
        || place.span.start >= place.span.end
        || place.span.end > span.end
    {
        return Err(Failure::Invalid(
            "invalid component span, receiver or element",
        ));
    }
    Ok(())
}

/// 调用实参、写入与借用局部来源的字段身份：同一声明在同一所属类型中只占一个身份与一种可写规则，重叠判定按身份相等进行。
fn validate_argument_fields(input: &Input) -> Result<(), Failure> {
    let mut fields = Vec::new();
    for statement in input.blocks.iter().flat_map(|block| &block.statements) {
        match &statement.op {
            Op::CallUnit { arguments, .. } => {
                fields.extend(arguments.iter().filter_map(|a| a.field))
            }
            Op::Write(place) => fields.extend(place.field),
            Op::MoveComponent { place, tail, .. }
            | Op::BorrowOpen {
                source: place,
                tail,
                ..
            } => {
                fields.extend(place.field);
                let mut owner = place.field.map(|p| p.field.ty);
                for next in tail {
                    if owner != Some(next.field.owner) {
                        return Err(Failure::Invalid("字段路径与前一级类型不一致"));
                    }
                    fields.push(*next);
                    owner = Some(next.field.ty);
                }
            }
            _ => {}
        }
    }
    if fields.is_empty() {
        return Ok(());
    }
    crate::input::validate_field_table(
        input.source_len,
        input.types.len(),
        crate::input::DuplicateFields::AllowIdentical,
        // 同一声明的可写规则须一致。
        fields
            .into_iter()
            .map(|place| (place.field, Some(place.access))),
    )
    .map_err(Failure::Invalid)
}

/// 结构和位置检查覆盖所有块，包括不可达块。
pub(crate) fn validate_structure(input: &Input) -> Result<(), Failure> {
    let mut outside_profile = Vec::new();
    if input.entry >= input.blocks.len() {
        return Err(Failure::Invalid("invalid entry block"));
    }
    if input
        .locals
        .iter()
        .any(|local| local.ty >= input.types.len())
    {
        return Err(Failure::Invalid("invalid local type"));
    }
    // Exclusive 根可整值替换，Shared 根不可；Captured 根保留外层绑定可变性以区分 L0134 与 L0135。
    if input.locals.iter().any(|local| !valid_local_root(local)) {
        return Err(Failure::Invalid("根能力与可变性或寿命不符"));
    }
    if input
        .callees
        .iter()
        .flatten()
        .any(|param| param.ty >= input.types.len())
    {
        return Err(Failure::Invalid("invalid parameter type"));
    }
    for (id, block) in input.blocks.iter().enumerate() {
        let mut unsupported = None;
        validate_span(block.span, input.source_len)?;
        if block.edge.successors().any(|id| id >= input.blocks.len()) {
            return Err(Failure::Invalid("invalid successor block"));
        }
        for (index, statement) in block.statements.iter().enumerate() {
            validate_span(statement.span, input.source_len)?;
            match statement.op {
                Op::StorageLive(id) | Op::StorageDead(id) => {
                    if !input.locals.get(id).is_some_and(|local| local.scoped) {
                        return Err(Failure::Invalid("存储边界要求已声明的显式寿命局部"));
                    }
                }
                Op::Init(id)
                | Op::Move(id)
                | Op::MoveCapture(id)
                | Op::ThreadCapture { local: id, .. } => {
                    if id >= input.locals.len() {
                        return Err(Failure::Invalid("invalid local"));
                    }
                }
                Op::ReplaceFresh(id) => {
                    if !input
                        .locals
                        .get(id)
                        .is_some_and(|local| local.replaceable())
                    {
                        return Err(Failure::Invalid("资源替换要求已声明的可变局部"));
                    }
                }
                Op::ReplaceFrom { source, to } => {
                    if source.field.is_some() || source.element.is_some() || source.receiver {
                        return Err(Failure::Invalid("资源赋值的 RHS 只能是整个局部"));
                    }
                    let (Some(rhs), Some(target)) =
                        (input.locals.get(source.local), input.locals.get(to))
                    else {
                        return Err(Failure::Invalid("资源赋值要求已声明的局部"));
                    };
                    if !target.replaceable() || rhs.ty != target.ty {
                        return Err(Failure::Invalid("资源赋值要求同类型的可变目标"));
                    }
                    if source.span.start < statement.span.start
                        || source.span.start >= source.span.end
                        || source.span.end > statement.span.end
                    {
                        return Err(Failure::Invalid("资源赋值 RHS 源码区间无效"));
                    }
                    if source.name.is_some_and(|target| {
                        target.start < statement.span.start
                            || target.start >= target.end
                            || target.end > source.span.start
                    }) {
                        return Err(Failure::Invalid("资源赋值目标名称区间无效"));
                    }
                }
                Op::Transfer { from, to } | Op::BindOwn { from, to } => {
                    let (Some(source), Some(target)) =
                        (input.locals.get(from), input.locals.get(to))
                    else {
                        return Err(Failure::Invalid("invalid transfer local"));
                    };
                    if matches!(statement.op, Op::BindOwn { .. })
                        && (target.mutable
                            || !target.scoped
                            || !matches!(
                            block.statements[..index].last().map(|s| &s.op),
                            Some(Op::StorageLive(local)) if *local == to))
                    {
                        return Err(Failure::Invalid("Own 交付须在绑定前直接打开不可变词法槽"));
                    }
                    if from == to || source.ty != target.ty {
                        return Err(Failure::Invalid(
                            "transfer requires distinct locals of the same type",
                        ));
                    }
                }
                Op::CallSharedFieldOwn {
                    callee,
                    ref arguments,
                    ref field,
                } => {
                    validate_call(input, callee, arguments, statement.span, Some(field))?;
                    if input.types[field.ty] != TypeClass::Copyable {
                        unsupported = Some("shared field call requires a resolved Copyable field");
                    }
                }
                Op::CallUnit {
                    callee,
                    ref arguments,
                    reserved_receiver,
                } => {
                    validate_call(input, callee, arguments, statement.span, None)?;
                    // 两阶段 receiver 是第一个实参，整根的 Inout。
                    if reserved_receiver
                        && !arguments.first().is_some_and(|receiver| {
                            receiver.field.is_none()
                                && receiver.element.is_none()
                                && input.callees[callee][0].mode == Mode::Inout
                        })
                    {
                        return Err(Failure::Invalid(
                            "a reserved receiver is the whole first inout argument",
                        ));
                    }
                }
                // 借用局部按根记录，由下方的借用局部根表统一校验。
                Op::BorrowOpen { source, .. } if source.receiver || source.element.is_some() => {
                    return Err(Failure::Invalid("借用局部的来源不带 receiver 或元素标志"));
                }
                // 借用局部可借根的一级字段：字段须属于根的类型。
                Op::BorrowOpen {
                    source:
                        Argument {
                            local,
                            field: Some(FieldPlace { field, .. }),
                            ..
                        },
                    ..
                } if input
                    .locals
                    .get(local)
                    .is_some_and(|root| root.ty != field.owner) =>
                {
                    return Err(Failure::Invalid(
                        "borrowed field belongs to a different owner type",
                    ));
                }
                Op::BorrowOpen { .. }
                | Op::BorrowRebind { .. }
                | Op::BorrowUse(_)
                | Op::BorrowClose(_) => {}
                Op::Write(place) => validate_write(input, place, statement.span)?,
                Op::MoveComponent {
                    place,
                    ref tail,
                    element,
                } => {
                    if element && place.field.is_some() {
                        return Err(Failure::Invalid("a moved element has no field"));
                    }
                    if element && place.name.is_some() && place.element_target_root().is_none() {
                        return Err(Failure::Invalid("invalid moved element root span"));
                    }
                    validate_component(input, place, statement.span)?;
                    // 移动专属分量的每一级拥有者都不能可复制。越界身份由字段表统一拒绝。
                    if place.field.iter().chain(tail.iter()).any(|p| {
                        [p.field.owner, p.field.ty]
                            .into_iter()
                            .any(|ty| input.types.get(ty) == Some(&TypeClass::Copyable))
                    }) {
                        return Err(Failure::Invalid("不能把复制字段投影为分量移出"));
                    }
                }
                Op::Escape(place) => {
                    if place.field.is_some() {
                        return Err(Failure::Invalid("an escape carries a whole local"));
                    }
                    validate_component(input, place, statement.span)?;
                }
            }
        }
        if let Some(reason) = unsupported {
            outside_profile.push((id, reason));
        }
    }
    crate::ownership::borrows::roots(input)?;
    validate_argument_fields(input)?;
    // 所有块的引用和区间均已查过。仅在有范围外的操作时才检查它们是否可达。
    if !outside_profile.is_empty() {
        let mut reached = vec![false; input.blocks.len()];
        let mut work = vec![input.entry];
        while let Some(id) = work.pop() {
            if !reached[id] {
                reached[id] = true;
                work.extend(input.blocks[id].edge.successors());
            }
        }
        if let Some((_, reason)) = outside_profile.into_iter().find(|(id, _)| reached[*id]) {
            return Err(Failure::Unsupported(reason));
        }
    }
    Ok(())
}

/// 返回清理计划只接受需要词法析构的资源槽。
pub(crate) fn validate_input(input: &Input) -> Result<(), Failure> {
    validate_structure(input)?;
    if crate::ownership::borrows::has_borrow_ops(input) {
        return Err(Failure::Unsupported("借用局部只由 check_flow 检查"));
    }
    if crate::ownership::has_writes_or_checks(input) {
        return Err(Failure::Unsupported(
            "写入、分量移出、逃逸与跨线程捕获只由 check_flow 检查",
        ));
    }
    crate::ownership::validate_own_arguments(input, false)?;
    if crate::ownership::has_reserved_receivers(input) {
        return Err(Failure::Unsupported("两阶段 receiver 只由 check_flow 检查"));
    }
    // 借用根不由本函数析构，清理计划不表达。
    if input.locals.iter().any(|local| local.root != Root::Owned) {
        return Err(Failure::Unsupported(
            "Inout 与 Borrow 形参根只由 check_flow 检查",
        ));
    }
    if input
        .locals
        .iter()
        .any(|local| input.types[local.ty] != TypeClass::LexicalResource)
    {
        return Err(Failure::Unsupported(
            "only lexical resource locals are supported",
        ));
    }
    Ok(())
}

/// 交付无环所有权分析需要的可达拓扑序。
pub fn validate(input: Input) -> Result<Validated, Failure> {
    let order = dag_order(&input)?;
    if order.iter().any(|&id| {
        input.blocks[id]
            .statements
            .iter()
            .any(|stmt| matches!(stmt.op, Op::StorageLive(_) | Op::StorageDead(_)))
    }) {
        return Err(Failure::Unsupported("DAG 返回清理不表示显式存储边界"));
    }
    Ok(Validated { input, order })
}

/// 从入口深度优先遍历可达块，指向仍在栈上的块的边即回边 `(源, 循环头)`，按发现顺序返回。投影产生的
/// 结构化循环可归约，这些回边恰是各循环体末尾回到循环头的边。
pub(crate) fn back_edges(input: &Input) -> Vec<(BlockId, BlockId)> {
    let mut active = vec![false; input.blocks.len()];
    let mut seen = vec![false; input.blocks.len()];
    let mut stack = vec![(input.entry, input.blocks[input.entry].edge.successors())];
    active[input.entry] = true;
    seen[input.entry] = true;
    let mut edges = Vec::new();
    while let Some((id, successors)) = stack.last_mut() {
        let id = *id;
        match successors.next() {
            Some(next) if active[next] => edges.push((id, next)),
            Some(next) if !seen[next] => {
                seen[next] = true;
                active[next] = true;
                stack.push((next, input.blocks[next].edge.successors()));
            }
            Some(_) => {}
            None => {
                active[id] = false;
                stack.pop();
            }
        }
    }
    edges
}

pub(crate) fn dag_order(input: &Input) -> Result<Vec<BlockId>, Failure> {
    validate_input(input)?;
    validated_dag_order(input)
}

/// 调用方已验证整图结构及各自允许的槽类型。逆后序保证前驱先于合流块。
pub(crate) fn validated_dag_order(input: &Input) -> Result<Vec<BlockId>, Failure> {
    #[derive(Clone, Copy)]
    enum Visit {
        Unseen,
        Active,
        Done,
    }
    let mut visits = vec![Visit::Unseen; input.blocks.len()];
    let mut stack = vec![(input.entry, input.blocks[input.entry].edge.successors())];
    visits[input.entry] = Visit::Active;
    let mut order = Vec::new();
    while let Some((id, successors)) = stack.last_mut() {
        match successors.next() {
            Some(next) => match visits[next] {
                Visit::Active => return Err(Failure::Unsupported("reachable cycle")),
                Visit::Done => {}
                Visit::Unseen => {
                    visits[next] = Visit::Active;
                    stack.push((next, input.blocks[next].edge.successors()));
                }
            },
            None => {
                visits[*id] = Visit::Done;
                order.push(*id);
                stack.pop();
            }
        }
    }
    order.reverse();
    Ok(order)
}

pub(crate) fn valid_local_root(local: &Local) -> bool {
    match local.root {
        Root::Owned => true,
        Root::Exclusive => local.mutable && !local.scoped,
        Root::Shared => !local.mutable && !local.scoped,
        Root::Captured => !local.scoped,
    }
}

#[cfg(kani)]
#[path = "graph_kani.rs"]
mod kani_proofs;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Block, Local, Mode, Parameter, Root, Statement};

    const END: Span = Span { start: 8, end: 8 };

    fn graph(edges: &[Edge]) -> Input {
        Input {
            source_len: END.end,
            types: vec![TypeClass::LexicalResource],
            callees: vec![],
            locals: vec![
                Local {
                    ty: 0,
                    scoped: false,
                    root: Root::Owned,
                    mutable: true
                };
                2
            ],
            entry: 0,
            blocks: edges
                .iter()
                .map(|&edge| Block {
                    statements: vec![],
                    edge,
                    span: END,
                })
                .collect(),
        }
    }

    #[test]
    fn entry_and_both_branch_targets_must_exist_even_off_path() {
        assert!(matches!(validate(graph(&[])), Err(Failure::Invalid(_))));
        for edge in [Edge::Goto(2), Edge::Branch(2, 0), Edge::Branch(0, 2)] {
            assert!(matches!(
                validate(graph(&[Edge::Return, edge])),
                Err(Failure::Invalid(_))
            ));
        }
    }

    #[test]
    fn every_statement_needs_existing_operands_and_compatible_transfer_slots() {
        for op in [
            Op::Init(2),
            Op::Move(2),
            Op::Transfer { from: 2, to: 0 },
            Op::Transfer { from: 0, to: 2 },
            Op::Transfer { from: 0, to: 0 },
            Op::Transfer { from: 0, to: 1 },
        ] {
            let mut input = graph(&[Edge::Return, Edge::Return]);
            input.types.push(TypeClass::LexicalResource);
            input.locals[1].ty = 1;
            input.blocks[1].statements.push(Statement {
                op: op.clone(),
                span: END,
            });
            assert!(
                matches!(validate(input), Err(Failure::Invalid(_))),
                "{op:?}"
            );
        }
    }

    #[test]
    fn outer_mutability_does_not_authorize_replacing_a_shared_capture() {
        let span = Span { start: 0, end: 1 };
        let source = Argument {
            local: 1,
            span,
            field: None,
            element: None,
            receiver: false,
            name: None,
        };
        for op in [Op::ReplaceFresh(0), Op::ReplaceFrom { source, to: 0 }] {
            let mut input = graph(&[Edge::Return]);
            input.blocks[0].statements = [Op::Init(0), Op::Init(1), op]
                .into_iter()
                .map(|op| Statement { op, span })
                .collect();
            input.locals[0].root = Root::Exclusive;
            assert!(validate_structure(&input).is_ok());
            input.locals[0].root = Root::Captured;
            assert!(matches!(
                validate_structure(&input),
                Err(Failure::Invalid(_))
            ));
        }
    }

    #[test]
    fn block_and_statement_spans_must_fit_source_even_off_path() {
        for span in [Span { start: 7, end: 6 }, Span { start: 8, end: 9 }] {
            let mut input = graph(&[Edge::Return, Edge::Return]);
            input.blocks[1].statements.push(Statement {
                op: Op::Init(0),
                span,
            });
            assert!(matches!(validate(input.clone()), Err(Failure::Invalid(_))));
            input.blocks[1].statements.clear();
            input.blocks[1].span = span;
            assert!(matches!(validate(input), Err(Failure::Invalid(_))));
        }
    }

    #[test]
    fn local_type_identity_and_capability_are_checked_even_when_unused() {
        let mut input = graph(&[Edge::Return]);
        input.locals[1].ty = 1;
        assert!(matches!(validate(input.clone()), Err(Failure::Invalid(_))));
        for class in [
            TypeClass::PureMoveOnly,
            TypeClass::Copyable,
            TypeClass::Unknown,
            TypeClass::Error,
        ] {
            input.types.truncate(1);
            input.types.push(class);
            assert!(matches!(
                validate(input.clone()),
                Err(Failure::Unsupported(_))
            ));
        }
        input.locals[1].ty = 0;
        assert!(validate(input).is_ok());
    }

    #[test]
    fn reachable_order_visits_each_block_once_after_all_of_its_predecessors() {
        let mut input = graph(&[
            Edge::Return,
            Edge::Goto(0),
            Edge::Branch(3, 1),
            Edge::Branch(1, 1),
            Edge::Goto(4),
        ]);
        input.entry = 2;
        input.blocks[1].statements.push(Statement {
            op: Op::Transfer { from: 1, to: 0 },
            span: END,
        });
        let checked = validate(input).unwrap();
        assert_eq!(checked.order(), &[2, 3, 1, 0]);
        assert_eq!(checked.input().entry, 2);
        assert_eq!(Edge::Branch(1, 1).successors().collect::<Vec<_>>(), [1]);
        assert_eq!(Edge::Branch(3, 1).successors().collect::<Vec<_>>(), [3, 1]);
    }

    #[test]
    fn a_reachable_back_edge_is_outside_the_dag_profile() {
        for input in [
            graph(&[Edge::Goto(0)]),
            graph(&[Edge::Goto(1), Edge::Branch(2, 0), Edge::Return]),
        ] {
            assert_eq!(validate_input(&input), Ok(()));
            assert!(matches!(validate(input), Err(Failure::Unsupported(_))));
        }
    }

    #[test]
    fn unreachable_invalid_reference_precedes_reachable_cycle_and_type_profile() {
        let mut input = graph(&[Edge::Goto(0), Edge::Goto(2)]);
        input.types[0] = TypeClass::Unknown;
        assert!(matches!(validate_input(&input), Err(Failure::Invalid(_))));
        assert!(matches!(validate(input), Err(Failure::Invalid(_))));
    }

    fn call_graph(callee: usize, arguments: Vec<Argument>) -> Input {
        let mut input = graph(&[Edge::Return, Edge::Return]);
        input.callees = vec![vec![
            Parameter {
                ty: 0,
                mode: Mode::Shared
            };
            2
        ]];
        input.blocks[1].statements.push(Statement {
            op: Op::CallUnit {
                callee,
                arguments,
                reserved_receiver: false,
            },
            span: Span { start: 1, end: 7 },
        });
        input
    }

    fn arg(local: usize, start: usize, end: usize) -> Argument {
        Argument {
            local,
            span: Span { start, end },
            field: None,
            element: None,
            receiver: false,
            name: None,
        }
    }

    #[test]
    fn calls_require_resolved_signatures_and_typed_positional_arguments_even_off_path() {
        let args = vec![arg(1, 1, 2), arg(0, 2, 7)];
        assert!(validate(call_graph(0, args.clone())).is_ok());
        assert!(matches!(
            validate(call_graph(1, args.clone())),
            Err(Failure::Invalid(_))
        ));
        for bad in [
            vec![],
            vec![arg(0, 2, 3)],
            vec![arg(0, 2, 3), arg(0, 3, 4), arg(0, 4, 5)],
            vec![arg(0, 2, 3), arg(2, 4, 5)],
        ] {
            assert!(matches!(
                validate(call_graph(0, bad)),
                Err(Failure::Invalid(_))
            ));
        }
        let mut input = call_graph(0, args);
        input.types.push(TypeClass::LexicalResource);
        input.callees[0][0].ty = 1;
        assert!(matches!(validate(input.clone()), Err(Failure::Invalid(_))));
        input.locals[1].ty = 1;
        assert!(validate(input.clone()).is_ok());
        input.callees.push(vec![Parameter {
            ty: 2,
            mode: Mode::Own,
        }]);
        assert!(matches!(validate(input), Err(Failure::Invalid(_))));
    }

    #[test]
    fn an_element_operand_cannot_contain_a_second_argument() {
        let mut receiver = arg(0, 1, 6);
        receiver.name = Some(Span { start: 1, end: 2 });
        receiver.element = Some(crate::input::ElementIndex::Unknown);
        let make = |index| {
            let mut input = call_graph(0, vec![receiver, index]);
            input.callees[0][0].mode = Mode::Inout;
            input.callees[0][1].mode = Mode::Own;
            input
        };
        for index in [arg(1, 1, 2), arg(1, 3, 4), arg(1, 4, 7), arg(1, 5, 6)] {
            assert!(matches!(
                validate_input(&make(index)),
                Err(Failure::Invalid(_))
            ));
        }
        let mut ordinary = make(arg(1, 3, 4));
        ordinary.callees[0][0].mode = Mode::Shared;
        assert!(matches!(
            validate_input(&ordinary),
            Err(Failure::Invalid(_))
        ));
    }

    #[test]
    fn direct_argument_spans_locate_distinct_operands_in_call_evaluation_order() {
        for (first, second) in [
            ((0, 2), (3, 4)),
            ((1, 2), (7, 8)),
            ((1, 2), (3, 9)),
            ((3, 2), (4, 5)),
            ((2, 2), (3, 4)),
            ((4, 6), (2, 3)),
            ((1, 4), (3, 6)),
        ] {
            let args = vec![arg(0, first.0, first.1), arg(1, second.0, second.1)];
            assert!(
                matches!(validate(call_graph(0, args)), Err(Failure::Invalid(_))),
                "{first:?} {second:?}"
            );
        }
        let mut input = call_graph(0, vec![]);
        input.callees[0].clear();
        assert!(validate(input).is_ok());
    }
}
