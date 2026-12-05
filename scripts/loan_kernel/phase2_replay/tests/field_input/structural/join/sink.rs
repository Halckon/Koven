//! 只重放简单被调方的打印位置及原资源退出次序。构造调用和 deinit 的实现另行验证。
use super::{Replay, ResolvedValue, Span, bytes, with_calls};
use koven_offline_kernel::{
    cleanup::trace::{self, Disposition},
    input::Op,
};
use lang_frontend::{
    name_resolution::SymbolKind,
    parser::{FunctionBody, FunctionForm, Item, NameMarker},
    type_checking::UnitCallTarget,
};
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Print(Span),
    Drop {
        origin: Span,
        parameter: Option<Span>,
    },
}

struct Sink {
    prints: Vec<Span>,
    // 按形参声明次序保存源码实参编号及形参位置。
    parameters: Vec<(usize, Span)>,
}

fn selected_sink(replay: &Replay<'_>, args: &[ResolvedValue<'_>]) -> Result<Sink, String> {
    let source = replay.source();
    let UnitCallTarget::Declaration(id) = args[0].instance.target() else {
        return Err("expected a source declaration".into());
    };
    let decl = source
        .names
        .index()
        .declarations()
        .get(id.index())
        .filter(|d| d.source_unit() == source.unit)
        .ok_or("expected a same-file sink")?;
    let Item::Function {
        extension_receiver: None,
        type_parameters,
        parameters,
        form:
            FunctionForm::ImplicitUnitBlock(block)
            | FunctionForm::Explicit {
                result_source: None,
                body: FunctionBody::Block(block),
                ..
            },
        ..
    } = source.item(decl.root())?
    else {
        return Err("expected a sink with a block body".into());
    };
    if !type_parameters.is_empty() || parameters.len() != args.len() {
        return Err("expected a concrete sink with all parameters supplied".into());
    }
    // resolved_values 已核对同步 Own 调用和类型。按选中的符号取实参，不能按书写次序配对。
    let mut slots = Vec::new();
    for parameter in parameters {
        let NameMarker::Present(name) = parameter.name else {
            return Err("missing parameter name".into());
        };
        let symbol = source.symbol_at(name, SymbolKind::ValueParameter)?;
        let index = args
            .iter()
            .position(|arg| arg.symbol == symbol)
            .ok_or("missing argument for sink parameter")?;
        slots.push((index, bytes(parameter.span)));
    }
    let prints = source
        .block(*block)?
        .iter()
        .map(|&id| source.literal_text(source.print_operand(source.expr_statement(id)?)?))
        .collect::<Result<_, String>>()?;
    Ok(Sink {
        prints,
        parameters: slots,
    })
}

type Routes = BTreeMap<Vec<usize>, Vec<Event>>;

pub(crate) fn exits(source: &str, selected: &str) -> Result<Routes, String> {
    super::with_source(source, |ast, names, typed| {
        let (replay, signature, body) = Replay::open_body(ast, names, typed, selected)?;
        Ok(project(&replay, signature, body, source.len())?.1)
    })
}

pub(super) fn project(
    replay: &Replay<'_>,
    signature: &super::UnitCallableSignature,
    body: &[super::StatementId],
    source_len: usize,
) -> Result<(super::Edge, Routes), String> {
    let mut sinks = Vec::new();
    let p = with_calls(replay, signature, body, source_len, |replay, args| {
        sinks.push(selected_sink(replay, args)?);
        Ok(())
    })?;
    let traces = trace::all_returns(&p.graph).map_err(|e| format!("{e:?}"))?;
    let origin = |event: &trace::Event| {
        let site = event.instance.site;
        p.graph.blocks[site.block].statements[site.init_index].span
    };
    let mut exits = BTreeMap::new();
    for (path, events) in traces {
        let mut output = Vec::new();
        // 同一次调用先收齐全部交付，再执行一次函数体，最后按形参逆序析构。
        for group in events.chunk_by(|a, b| (a.step, a.statement) == (b.step, b.statement)) {
            let first = &group[0];
            if group
                .iter()
                .all(|e| matches!(e.disposition, Disposition::Return))
            {
                output.extend(group.iter().map(|e| Event::Drop {
                    origin: origin(e),
                    parameter: None,
                }));
                continue;
            }
            let block = &p.graph.blocks[path[first.step]];
            let Op::CallUnit { callee, .. } = &block.statements[first.statement].op else {
                return Err("expected an Own call".into());
            };
            let sink = &sinks[*callee];
            if group.len() != sink.parameters.len()
                || group
                    .iter()
                    .enumerate()
                    .any(|(argument, e)| e.disposition != (Disposition::Own { argument }))
            {
                return Err("incomplete sink handoff".into());
            }
            output.extend(sink.prints.iter().copied().map(Event::Print));
            for &(argument, parameter) in sink.parameters.iter().rev() {
                output.push(Event::Drop {
                    origin: origin(&group[argument]),
                    parameter: Some(parameter),
                });
            }
        }
        exits.insert(path, output);
    }
    Ok((p.graph.blocks[p.graph.entry].edge, exits))
}
