//! 通用投影使用 LocalId；E2 使用 UnitSymbolId。直接整根调用按原声明建立对应，不能靠同型替换。
use super::{Body, Effect, Graph, Kind, host, reference};
use lang_frontend::type_checking::ParameterMode;
use lang_frontend_kernel::input::{Edge, Input, Mode, Op, Root, TypeClass};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn verify(body: &Body<'_>, graph: &Graph<'_>, input: &Input) -> Result<(), String> {
    let trace = reference(body, graph)?;
    let [block] = &input.blocks[..] else {
        return Err("B05: unsupported kernel control flow".into());
    };
    if input.entry != 0 || !matches!(block.edge, Edge::Return) {
        return Err("B05: different kernel entry".into());
    }
    // 本层只比较所有实参均落在槽中的直接调用。无独占使用的 Copyable 只看 E2。
    let exclusive: BTreeSet<_> = trace
        .operands
        .values()
        .filter(|a| a.effect == Effect::Inout)
        .filter_map(|a| a.root)
        .collect();
    let mut expected = BTreeMap::new();
    let mut untracked = BTreeSet::new();
    for (&symbol, root) in &trace.roots {
        let class = host::type_class(trace.typed, root.ty)?;
        if class == TypeClass::Copyable && !exclusive.contains(&symbol) {
            untracked.insert(symbol);
            continue;
        }
        expected.insert(host::bytes(root.init), (symbol, root, class));
    }
    if expected.is_empty()
        || trace.operands.values().any(|a| {
            a.parameter.is_none() || a.root.is_none_or(|symbol| untracked.contains(&symbol))
        })
    {
        return Err("B05: unsupported kernel operands without direct tracked slots".into());
    }
    if expected.len() != input.locals.len() {
        return Err("B05: different number of kernel slots".into());
    }
    let mut slots = Vec::new();
    let mut types = BTreeMap::new();
    let mut returned = trace
        .return_operand
        .filter(|(symbol, _)| !untracked.contains(symbol));
    let mut calls = graph.blocks[graph.entry]
        .steps
        .iter()
        .filter_map(|s| match &s.kind {
            // 零实参直接调用无跟踪操作数，进入与派发由 E2 单独核销。
            Kind::Call(call) if !call.arguments.is_empty() => Some((host::bytes(s.span), call)),
            _ => None,
        });
    for (index, s) in block.statements.iter().enumerate() {
        match &s.op {
            Op::Init(slot) => {
                // 形参和直接局部按声明顺序各占一个槽。每项声明只能核销一次。
                let (span, (symbol, root, class)) = expected
                    .pop_first()
                    .ok_or("B05: extra kernel initializer")?;
                let local = input.locals.get(*slot).ok_or("B05: missing kernel slot")?;
                let capability = match root.mode {
                    ParameterMode::Value => Root::Owned,
                    ParameterMode::Borrow => Root::Shared,
                    ParameterMode::Inout => Root::Exclusive,
                };
                let next = types.len();
                if *slot != slots.len()
                    || s.span != span
                    || local.scoped
                    || local.root != capability
                    || local.ty != *types.entry(root.ty).or_insert(next)
                    || input.types.get(local.ty) != Some(&class)
                    || local.mutable != root.mutable
                {
                    return Err("B05: different kernel root".into());
                }
                slots.push(symbol);
            }
            Op::CallUnit {
                callee,
                arguments,
                reserved_receiver: false,
            } => {
                let (span, call) = calls.next().ok_or("B05: extra kernel call")?;
                let modes = input
                    .callees
                    .get(*callee)
                    .ok_or("B05: missing kernel callee")?;
                if s.span != span
                    || call.receiver.is_some()
                    || call.arguments.len() != arguments.len()
                    || modes.len() != arguments.len()
                {
                    return Err("B05: different direct call".into());
                }
                for ((arg, param), source) in arguments.iter().zip(modes).zip(&call.arguments) {
                    let a = trace.operands[&source.id];
                    let mode = match a.effect {
                        Effect::Copy | Effect::Move => Mode::Own,
                        Effect::Shared => Mode::Shared,
                        Effect::Inout => Mode::Inout,
                        _ => return Err("B05: unsupported kernel argument".into()),
                    };
                    if slots.get(arg.local) != a.root.as_ref()
                        || param.mode != mode
                        || param.ty != input.locals[arg.local].ty
                        || arg.span != host::bytes(a.begin)
                        || arg.name != (mode == Mode::Inout).then_some(host::bytes(a.span))
                        || arg.field.is_some()
                        || arg.element.is_some()
                        || arg.receiver
                    {
                        return Err("B05: different argument slot or mode".into());
                    }
                }
            }
            Op::Move(slot) => {
                let root = slots.get(*slot).ok_or("B05: missing return slot")?;
                if returned.take() != Some((*root, s.span)) || index + 1 != block.statements.len() {
                    return Err("B05: different return slot or site".into());
                }
            }
            _ => return Err("B05: unsupported kernel operation".into()),
        }
    }
    if !expected.is_empty() {
        return Err("B05: missing tracked kernel root".into());
    }
    if returned.is_some() {
        return Err("B05: missing return move".into());
    }
    if calls.next().is_some() {
        return Err("B05: missing kernel call".into());
    }
    // 直线域按表达式完成位置交错核对。若右值调用与声明同处结束，先调用再初始化。
    if !block
        .statements
        .iter()
        .is_sorted_by_key(|s| (s.span.end, matches!(s.op, Op::Init(_))))
    {
        return Err("B05: different initialization and call order".into());
    }
    Ok(())
}
