//! 仅验证 K02 样例中的直线整根操作。先按 B04 核过的同轮事实推演，
//! 再分别对照内核和前端。B06 的构造器限于带打印析构的 String，故只复用其轨迹校验。
use super::*;
use call_graph::{Body, Kind, Step, with_source};
use host::bytes;
use lang_frontend::{
    name_resolution::{SymbolKind, UnitDeclaration, UnitSymbolId},
    ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitValueDeliveryKind, kernel_projection::project_function,
    },
    parser::NameMarker,
    type_checking::{ParameterMode, UnitCallTarget, UnitExpressionId, UnitStatementId},
};
use lang_frontend_kernel::{
    cleanup::{
        FlowFlagPlan, OwnerResources, ResourceId, dag_flags,
        trace::{Disposition, Event, Instance, Replay},
    },
    input::{Edge, Input, Mode, Op, Root, Span as Site, TypeClass},
    ownership::{LinearRejection, linear_diagnostics},
};
use rejected_witness::SOURCE as REJECTED;

type Diagnostic = (&'static str, Site, Site, Site);
type Delivery = (UnitExpressionId, UnitExpressionId, UnitSymbolId, Span, Span);
type NamedDrop = (UnitDropPoint, UnitSymbolId, Span);

#[derive(Default)]
struct Expected {
    errors: Vec<Diagnostic>,
    moves: Vec<Delivery>,
    drops: Vec<NamedDrop>,
}

enum State {
    Live(usize, Span),
    Moved(Site),
    Released,
}

struct Slot {
    symbol: UnitSymbolId,
    state: State,
}

// 右值不可用时写入不会生效，错误列表本身无法证明目标正确。
fn transfer_matches(
    step: &lang_frontend_kernel::input::Statement,
    from: usize,
    to: usize,
    at: Site,
    assignment: Option<(Site, Site)>,
) -> bool {
    match (&step.op, assignment) {
        (Op::Transfer { from: src, to: dst }, None)
            if *src == from && *dst == to && step.span == at =>
        {
            true
        }
        (Op::ReplaceFrom { source, to: dst }, Some((expr, target)))
            if *dst == to
                && step.span == expr
                && source.name == Some(target)
                && source.span == at
                && source.local == from
                && source.field.is_none()
                && source.element.is_none()
                && !source.receiver =>
        {
            true
        }
        _ => false,
    }
}

// 构造序号跟随实例，移出位置留在原槽。自赋值不消费实例。
fn transfer(
    f: &output_host::Source<'_>,
    slots: &mut [Slot],
    value: lang_frontend::ast::ExpressionId,
    to: usize,
    step: &lang_frontend_kernel::input::Statement,
    assignment: Option<(Span, Span)>,
) -> Result<usize, String> {
    let symbol = f.named_symbol(value)?;
    let from = slots
        .iter()
        .position(|s| s.symbol == symbol)
        .ok_or("unbound source")?;
    let at = bytes(f.expression(value)?.span());
    if !transfer_matches(
        step,
        from,
        to,
        at,
        assignment.map(|(expr, target)| (bytes(expr), bytes(target))),
    ) {
        return Err("different transfer".into());
    }
    let State::Live(instance, _) = slots[from].state else {
        return Err("expected an available resource".into());
    };
    if from != to {
        slots[from].state = State::Moved(at);
    }
    Ok(instance)
}

fn event(owner: usize, init_index: usize, statement: usize, disposition: Disposition) -> Event {
    Event {
        step: 0,
        statement,
        owner,
        instance: Instance {
            site: ResourceId {
                block: 0,
                init_index,
            },
            occurrence: 1,
        },
        disposition,
    }
}

fn obligation(owner: usize, init_index: usize) -> OwnerResources {
    OwnerResources {
        owner,
        always_owned: true,
        origins: [ResourceId {
            block: 0,
            init_index,
        }]
        .into(),
    }
}

#[derive(Clone, Copy)]
struct ExpectedCall<'a> {
    site: Span,
    declaration: &'a UnitDeclaration,
    root: UnitSymbolId,
}

// 只接受同轮指定的一元消费声明和直接整根实参。中立参数表不携带声明身份。
fn selected_call(
    f: &output_host::Source<'_>,
    site: &Step,
    expression: UnitExpressionId,
    slots: &[Slot],
    input: &Input,
    step: &lang_frontend_kernel::input::Statement,
    expected: Option<&ExpectedCall<'_>>,
) -> Result<(usize, Delivery), String> {
    let Kind::Call(call) = &site.kind else {
        return Err("missing call".into());
    };
    let (
        UnitCallTarget::Declaration(target),
        [arg],
        Op::CallUnit {
            callee,
            arguments,
            reserved_receiver: false,
        },
    ) = (call.target, call.arguments.as_slice(), &step.op)
    else {
        return Err("expected a direct unary call".into());
    };
    let formal = f
        .typed
        .signatures()
        .declaration(target)
        .and_then(|s| s.callable())
        .and_then(|s| s.parameters().get(arg.selected.parameter_index()))
        .ok_or("missing selected parameter")?;
    let symbol = f.named_symbol(arg.id.expression())?;
    let owner = slots
        .iter()
        .position(|s| s.symbol == symbol)
        .ok_or("unbound argument")?;
    let declaration = if let Some(want) = expected {
        if want.site != site.span {
            return Err("different call site".into());
        }
        if want.root != symbol {
            return Err("different argument root".into());
        }
        want.declaration
    } else {
        host::function(f.names, "take")?
    };
    let span = f.expression(arg.id.expression())?.span();
    let Some([parameter]) = input.callees.get(*callee).map(Vec::as_slice) else {
        return Err("expected one parameter".into());
    };
    let [actual] = arguments.as_slice() else {
        return Err("expected one operand".into());
    };
    if site.id != expression
        || target != declaration.id()
        || call.target_span != Some(declaration.name_span())
        || step.span != bytes(site.span)
        || formal.mode() != ParameterMode::Value
        || arg.selected.parameter_index() != 0
        || arg.selected.parameter_type() != formal.ty()
        || arg.selected.mode() != formal.mode()
        || f.typed.symbol_type(symbol) != Some(formal.ty())
        || actual.local != owner
        || actual.span != bytes(span)
        || actual.receiver
        || actual.field.is_some()
        || actual.element.is_some()
        || actual.name.is_some()
        || parameter.mode != Mode::Own
        || parameter.ty != input.locals[owner].ty
    {
        return Err("different call, formal or owner".into());
    }
    Ok((owner, (site.id, arg.id, symbol, span, formal.span())))
}

fn function_block(body: &Body<'_>) -> Result<UnitStatementId, String> {
    let f = body.facts();
    f.ast
        .statements()
        .iter()
        .find(|(_, s)| s.span() == body.span() && matches!(s.payload(), Statement::Block { .. }))
        .map(|(id, _)| UnitStatementId::new(f.unit, id))
        .ok_or_else(|| "missing block".into())
}

// 内核的字节坐标不含 SourceId。投影时一并保留实际声明，禁止从待比较的 Body 补造来源。
struct Projected {
    declaration: Span,
    input: Input,
}

fn source_and_declaration<'a>(
    unit: &'a call_graph::Unit<'_>,
    body: &Body<'_>,
) -> Result<(&'a str, Span), String> {
    let f = body.facts();
    let text = unit
        .snapshot
        .sources()
        .source_text(f.ast.source_id())
        .map_err(host::message)?;
    let node = f
        .ast
        .items()
        .get(body.declaration().root())
        .map_err(host::message)?;
    Ok((text, node.span()))
}

fn projected(unit: &call_graph::Unit<'_>, body: &Body<'_>) -> Result<Projected, String> {
    let f = body.facts();
    let (source, declaration) = source_and_declaration(unit, body)?;
    let projection = project_function(source, f.ast, f.names, f.typed, body.declaration())?;
    Ok(Projected {
        declaration,
        input: projection.single()?.clone(),
    })
}

// 清单内一个 own 形参或一条语句对应一个操作。操作数的槽号不能充当源码符号。
fn check(
    unit: &call_graph::Unit<'_>,
    body: &Body<'_>,
    projection: &Projected,
) -> Result<Expected, String> {
    check_with_targets(unit, body, projection, None)
}

// 原清单仍只允许 take。显式清单按求值顺序逐条核销，不能按同签名函数名集合放行。
fn check_with_targets(
    unit: &call_graph::Unit<'_>,
    body: &Body<'_>,
    projection: &Projected,
    targets: Option<&[ExpectedCall<'_>]>,
) -> Result<Expected, String> {
    let f = body.facts();
    let input = &projection.input;
    let (text, declaration) = source_and_declaration(unit, body)?;
    let graph = body.project()?;
    body.verify(&graph)?;
    let ([source], [block]) = (graph.blocks.as_slice(), input.blocks.as_slice()) else {
        return Err("expected straight-line input".into());
    };
    if projection.declaration != declaration
        || input.source_len != text.len()
        || block.span != bytes(declaration)
    {
        return Err("projection source or declaration differs".into());
    }
    let root = function_block(body)?.statement();
    let statements = f.block(root)?;
    let params = body.signature().parameters();
    if !matches!(source.edge, Edge::Return)
        || statements.len() + params.len() != block.statements.len()
    {
        return Err("changed straight-line effects".into());
    }
    let mut calls = source
        .steps
        .iter()
        .filter(|s| matches!(s.kind, Kind::Call(_)));
    let mut targets = targets.map(|entries| entries.iter());
    let mut slots: Vec<Slot> = vec![];
    let mut expected = Expected::default();
    let mut errors = vec![];
    let mut trace = vec![];
    let mut plan = FlowFlagPlan::default();
    let after = |id| UnitDropPoint::AfterStatement(UnitStatementId::new(f.unit, id));
    for (i, step) in block.statements.iter().enumerate() {
        let mut instance = i;
        let (symbol, origin, span, mutable) = if let Some(param) = params.get(i) {
            let symbol = param.symbol().ok_or("unnamed parameter")?;
            let name = f.names.source_units()[f.unit.index()]
                .resolution()
                .symbols()
                .iter()
                .find(|s| s.id() == symbol.symbol())
                .ok_or("missing parameter name")?
                .span();
            if param.mode() != ParameterMode::Value
                || f.typed.symbol_type(symbol) != Some(param.ty())
            {
                return Err("expected an own parameter".into());
            }
            (symbol, name, param.span(), false)
        } else {
            let id = statements[i - params.len()];
            let stmt = f.statement(id)?;
            match *stmt.payload() {
                Statement::LocalVariable { declaration } => {
                    let Item::Variable {
                        name: NameMarker::Present(name),
                        kind,
                        initializer,
                        ..
                    } = *f.item(declaration)?
                    else {
                        return Err("missing local declaration".into());
                    };
                    let symbol = f.symbol_at(name, SymbolKind::Variable)?;
                    if f.typed.expression_type(f.id(initializer)) != f.typed.symbol_type(symbol) {
                        return Err("different initializer type".into());
                    }
                    if f.typed.construction(f.id(initializer)).is_none() {
                        let to = slots.len();
                        instance = transfer(f, &mut slots, initializer, to, step, None)?;
                    }
                    (symbol, name, stmt.span(), kind == VariableKind::Var)
                }
                Statement::Expression { expression } => {
                    if let Expression::Assignment { target, value, .. } =
                        *f.expression(expression)?.payload()
                    {
                        let symbol = f.named_symbol(target)?;
                        let owner = slots
                            .iter()
                            .position(|s| s.symbol == symbol)
                            .ok_or("unbound target")?;
                        let target = f.expression(target)?.span();
                        if f.typed.expression_type(f.id(value)) != f.typed.symbol_type(symbol)
                            || matches!(slots[owner].state, State::Released)
                        {
                            return Err("different replacement".into());
                        }
                        if f.typed.construction(f.id(value)).is_none() {
                            instance = transfer(
                                f,
                                &mut slots,
                                value,
                                owner,
                                step,
                                Some((f.expression(expression)?.span(), target)),
                            )?;
                            if matches!(slots[owner].state, State::Live(old, _) if old == instance)
                            {
                                // 自赋值仍是一次写入。只更新正式绑定的来源，不析构或重建实例。
                                slots[owner].state = State::Live(instance, stmt.span());
                                continue;
                            }
                        } else if !matches!(step.op, Op::ReplaceFresh(n) if n == owner)
                            || step.span != bytes(target)
                        {
                            return Err("different replacement".into());
                        }
                        let slot = &mut slots[owner];
                        if let State::Live(init, origin) = slot.state {
                            trace.push(event(owner, init, i, Disposition::Overwrite));
                            plan.overwrites.insert((0, i), obligation(owner, init));
                            expected.drops.push((
                                UnitDropPoint::AfterExpression(f.id(value)),
                                symbol,
                                origin,
                            ));
                        }
                        slot.state = State::Live(instance, stmt.span());
                        continue;
                    }
                    let site = calls.next().ok_or("missing B04 call")?;
                    let target = targets
                        .as_mut()
                        .map(|entries| entries.next().ok_or("unlisted call"))
                        .transpose()?;
                    let (owner, delivery) =
                        selected_call(f, site, f.id(expression), &slots, input, step, target)?;
                    let (_, _, _, span, formal) = delivery;
                    let slot = &mut slots[owner];
                    match slot.state {
                        State::Live(init, _) => {
                            trace.push(event(owner, init, i, Disposition::Own { argument: 0 }));
                            expected.moves.push(delivery);
                            slot.state = State::Moved(bytes(span));
                        }
                        State::Released => return Err("unexpected use of pure slot".into()),
                        State::Moved(prior) => {
                            errors.push(LinearRejection {
                                statement: i,
                                code: "MOVE_UNAVAILABLE",
                                local: owner,
                                span: bytes(span),
                                conflict: None,
                                prior_move: Some(prior),
                            });
                            expected
                                .errors
                                .push(("L0131", bytes(span), prior, bytes(formal)));
                        }
                    }
                    continue;
                }
                _ => return Err("unexpected statement".into()),
            }
        };
        let owner = slots.len();
        let local = input.locals.get(owner).ok_or("missing slot")?;
        let class = host::type_class(f.typed, f.typed.symbol_type(symbol).ok_or("untyped root")?)?;
        if (instance == i
            && (!matches!(step.op, Op::Init(n) if n == owner) || step.span != bytes(span)))
            || local.root != Root::Owned
            || local.scoped
            || local.mutable != mutable
            || input.types.get(local.ty) != Some(&class)
        {
            return Err("different initialization".into());
        }
        let state = match class {
            TypeClass::LexicalResource => State::Live(instance, origin),
            // 清单中唯一的 Pure 从未读取。前端在声明后释放，内核在返回表中单列。
            TypeClass::PureMoveOnly if i >= params.len() => {
                plan.immediate
                    .returns
                    .entry(0)
                    .or_default()
                    .push(obligation(owner, i));
                expected
                    .drops
                    .push((after(statements[i - params.len()]), symbol, origin));
                State::Released
            }
            _ => return Err("unexpected class".into()),
        };
        slots.push(Slot { symbol, state });
    }
    if calls.next().is_some()
        || targets.is_some_and(|entries| entries.len() != 0)
        || slots.len() != input.locals.len()
        || linear_diagnostics(input).map_err(|e| format!("{e:?}"))? != errors
    {
        return Err("different calls, roots or ordered rejections".into());
    }
    if errors.is_empty() {
        let returns = plan.returns.entry(0).or_default();
        for (owner, slot) in slots.iter().enumerate().rev() {
            if let State::Live(init, origin) = slot.state {
                trace.push(event(
                    owner,
                    init,
                    block.statements.len(),
                    Disposition::Return,
                ));
                returns.push(obligation(owner, init));
                expected.drops.push((after(root), slot.symbol, origin));
            }
        }
        Replay::new(input)
            .and_then(|r| r.verify(&[0], &trace))
            .map_err(|e| format!("{e:?}"))?;
        if dag_flags(input).map_err(|e| format!("{e:?}"))? != plan {
            return Err("different cleanup obligations".into());
        }
    }
    Ok(expected)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Evidence {
    NoDropDue(usize),
    Checked(usize),
    MissingUnitDrops,
    Rejected(usize),
}

use Evidence::*;

// 与历史前端的整文件规划共用坐标。只核对原清单的离线义务，正式表仍须为空。
fn check_rejected_take(unit: &call_graph::Unit<'_>, rows: &[Expected]) -> Result<(), String> {
    let [take, first, second] = rows else {
        return Err("incomplete rejected unit".into());
    };
    let body = unit.function("take")?;
    let f = body.facts();
    let [parameter] = body.signature().parameters() else {
        return Err("expected one parameter".into());
    };
    let [(UnitDropPoint::AfterStatement(exit), owner, origin)] = take.drops.as_slice() else {
        return Err("expected one lexical drop of take's parameter".into());
    };
    let (source, declaration) = source_and_declaration(unit, &body)?;
    if !take.errors.is_empty()
        || !take.moves.is_empty()
        || parameter.symbol() != Some(*owner)
        || *exit != function_block(&body)?
        || !rejected_witness::matches_take(
            source,
            body.declaration().name(),
            declaration,
            parameter.span(),
            *origin,
            f.statement(exit.statement())?.span(),
        )
    {
        return Err("different rejected-unit parameter or exit".into());
    }
    let name = |start| Site {
        start,
        end: start + 1,
    };
    let errors = rejected_witness::REJECTIONS
        .map(|(primary, prior)| ("L0131", name(primary), name(prior), bytes(parameter.span())));
    if first.errors != errors[..1] || second.errors != errors[1..] {
        return Err("different rejected-unit errors".into());
    }
    Ok(())
}

// 同轮前端的整张表按原顺序核销，不能在按函数分组时漏掉无主的诊断或多出的动作。
fn compare_unit(unit: &call_graph::Unit<'_>, rows: &[Expected]) -> Result<Vec<Evidence>, String> {
    compare_product(unit, rows, unit.observe()?)
}

fn compare_product(
    unit: &call_graph::Unit<'_>,
    rows: &[Expected],
    owned: lang_frontend::ownership_checking::CompilationUnitOwnership,
) -> Result<Vec<Evidence>, String> {
    if !owned.is_compatible_with(unit.validated) || !owned.deferred().is_empty() {
        return Err("incomplete ownership facts".into());
    }
    let published = owned.diagnostics().is_empty();
    let mut deliveries = owned.value_deliveries().iter();
    let mut drops = owned.drops().iter();
    let mut diagnostics = Vec::new();
    let mut evidence = vec![];
    for row in rows {
        if !row.errors.is_empty() {
            diagnostics.extend_from_slice(&row.errors);
            evidence.push(Rejected(row.errors.len()));
            continue;
        }
        if !published {
            evidence.push(MissingUnitDrops);
            continue;
        }
        for &(call, arg, root, span, formal) in &row.moves {
            if !deliveries.next().is_some_and(|d| {
                d.call() == call
                    && d.argument() == arg
                    && d.span() == span
                    && d.parameter_span() == Some(formal)
                    && d.kind() == UnitValueDeliveryKind::Move
                    && d.place().is_some_and(|p| p.is_root() && p.root() == root)
            }) {
                return Err("missing or different handoff".into());
            }
        }
        for &(point, root, origin) in &row.drops {
            if !drops.next().is_some_and(|d| {
                d.point() == point
                    && d.target() == UnitDropTarget::Named(root)
                    && d.value_origin() == origin
                    && !d.is_conditional_temporary()
            }) {
                return Err("missing or different cleanup".into());
            }
        }
        evidence.push(if row.drops.is_empty() {
            NoDropDue(row.moves.len())
        } else {
            Checked(row.drops.len())
        });
    }
    if deliveries.next().is_some() || drops.next().is_some() {
        return Err("extra handoff or cleanup".into());
    }
    let user = unit.snapshot.parsed_files()[0].source_id();
    let owned = if published {
        owned
    } else {
        *owned
            .validate()
            .err()
            .ok_or("rejected unit granted execution")?
    };
    if let compare::Comparison::Different(reason) =
        compare::compare_observed(owned, user, diagnostics.into_iter())?
    {
        return Err(reason);
    }
    let source = unit
        .snapshot
        .sources()
        .source_text(user)
        .map_err(host::message)?;
    if source == REJECTED {
        check_rejected_take(unit, rows)?;
    }
    Ok(evidence)
}

fn references(unit: &call_graph::Unit<'_>, names: &[&str]) -> Result<Vec<Expected>, String> {
    let mut rows = vec![];
    for name in names {
        let body = unit.function(name)?;
        rows.push(
            check(unit, &body, &projected(unit, &body)?).map_err(|e| format!("{name}: {e}"))?,
        );
    }
    Ok(rows)
}

#[derive(Clone, Copy, Debug)]
struct Verified {
    input: u64,
    outcome: Evidence,
}

fn verify(source: &str, names: &[&str]) -> Result<Vec<Verified>, String> {
    with_source(source, |unit| {
        // 取实际参与本轮分析的完整源码。调用方附上的清单路径不能替代输入身份。
        let user = unit.snapshot.parsed_files()[0].source_id();
        let text = unit
            .snapshot
            .sources()
            .source_text(user)
            .map_err(host::message)?;
        let input = fingerprint(text);
        let outcomes = compare_unit(unit, &references(unit, names)?)?;
        Ok(outcomes
            .into_iter()
            .map(|outcome| Verified { input, outcome })
            .collect())
    })
}

// 只有原路径、原函数都有完整证据才允许准入。拆出的 take 不能替代原单元。
fn admitted(cases: &[Unit], rows: &[(&str, &str, Verified)]) -> bool {
    let mut actual = rows.iter();
    for unit in cases {
        for (name, scope, outcome) in &unit.rows {
            if *scope != Required {
                continue;
            }
            let Some(&(path, function, ref evidence)) = actual.next() else {
                return false;
            };
            if path != unit.path || function != name || evidence.input != unit.input {
                return false;
            }
            match (outcome, &evidence.outcome) {
                (AgreeDiagnostics { rejected_count }, Rejected(n)) if rejected_count == n => {}
                (
                    AgreeAcceptedAndCleanup {
                        lexical_drops: 0,
                        immediate_releases: 0,
                    },
                    NoDropDue(_),
                ) => {}
                (
                    AgreeAcceptedAndCleanup {
                        lexical_drops,
                        immediate_releases,
                    },
                    Checked(n),
                ) if lexical_drops + immediate_releases == *n => {}
                _ => return false,
            }
        }
    }
    actual.next().is_none()
}

fn isolated_source() -> &'static str {
    REJECTED
        .split_once("fun repeatedMove")
        .expect("missing rejected caller")
        .0
}

#[test]
fn all_required_rows_keep_the_original_unit_gap_visible() -> Result<(), String> {
    let cases = manifest();
    let mut rows = vec![];
    for (source, expected) in [ACCEPTED, REJECTED, include_str!("excluded.ko")]
        .into_iter()
        .zip(&cases)
    {
        assert_eq!(&replay(&expected.path, source), expected);
        let names: Vec<_> = expected
            .rows
            .iter()
            .filter(|(_, scope, _)| *scope == Required)
            .map(|(name, ..)| name.as_str())
            .collect();
        if !names.is_empty() {
            let evidence = verify(source, &names)?;
            rows.extend(
                names
                    .into_iter()
                    .zip(evidence)
                    .map(|(name, outcome)| (expected.path.as_str(), name, outcome)),
            );
        }
    }
    let accepted = "k02_cases/accepted.ko";
    let rejected = "k02_cases/rejected.ko";
    assert_eq!(
        rows.iter()
            .map(|&(path, name, verified)| (path, name, verified.outcome))
            .collect::<Vec<_>>(),
        [
            (accepted, "take", Checked(1)),
            (accepted, "consumeWhole", NoDropDue(1)),
            (accepted, "reinitialize", NoDropDue(2)),
            (accepted, "multipleLocals", Checked(3)),
            (rejected, "take", MissingUnitDrops),
            (rejected, "repeatedMove", Rejected(1)),
            (rejected, "interleavedErrors", Rejected(2)),
        ]
    );
    assert!(admitted(&cases[..1], &rows[..4]));
    assert!(!admitted(&cases, &rows));
    assert!(!admitted(&cases, &rows[..4]));
    let [isolated_take] = verify(isolated_source(), &["take"])?.try_into().unwrap();
    assert_eq!(isolated_take.outcome, Checked(1));
    assert_ne!(isolated_take.input, rows[4].2.input);
    let mut replaced = rows.clone();
    replaced[4].2 = isolated_take;
    assert!(!admitted(&cases, &replaced));
    // 即使目标行本来就是 Checked(1)，同名同结论也不能替换整份输入。
    replaced[0].2 = isolated_take;
    assert!(!admitted(&cases[..1], &replaced[..4]));
    Ok(())
}

#[test]
fn take_projection_requires_the_original_source_even_at_identical_offsets() -> Result<(), String> {
    let changed = REJECTED.replace("Handle(2)", "Handle(3)");
    assert_ne!(changed, REJECTED);
    assert_eq!(changed.len(), REJECTED.len());
    with_source(REJECTED, |unit| {
        let body = unit.function("take")?;
        let original = projected(unit, &body)?;
        check(unit, &body, &original)?;
        for source in [isolated_source(), &changed, REJECTED] {
            let foreign = with_source(source, |other| {
                let foreign_body = other.function("take")?;
                let projection = projected(other, &foreign_body)?;
                check(other, &foreign_body, &projection)?;
                Ok(projection)
            })?;
            assert_ne!(
                foreign.declaration.source_id(),
                original.declaration.source_id()
            );
            assert_eq!(foreign.input.blocks[0].span, original.input.blocks[0].span);
            assert_eq!(
                foreign.input.blocks[0].statements[0].span,
                original.input.blocks[0].statements[0].span
            );
            assert_eq!(
                check(unit, &body, &foreign).err().as_deref(),
                Some("projection source or declaration differs")
            );
        }
        Ok(())
    })
}

#[test]
fn take_input_requires_full_length_and_the_entire_declaration_span() -> Result<(), String> {
    with_source(REJECTED, |unit| {
        let body = unit.function("take")?;
        let mut projection = projected(unit, &body)?;
        check(unit, &body, &projection)?;
        // 只换入截短文件的原始 Input，保留原文件声明，仍不能沿用重叠的 Init。
        let isolated = with_source(isolated_source(), |other| {
            projected(other, &other.function("take")?)
        })?;
        let original = std::mem::replace(&mut projection.input, isolated.input);
        assert_ne!(projection.input.source_len, original.source_len);
        assert!(check(unit, &body, &projection).is_err());
        projection.input = original;
        projection.input.blocks[0].span.start += 1;
        assert!(check(unit, &body, &projection).is_err());
        Ok(())
    })
}

#[test]
fn unpublished_take_still_requires_its_own_lexical_drop() -> Result<(), String> {
    with_source(REJECTED, |unit| {
        let mut rows = references(unit, &["take", "repeatedMove", "interleavedErrors"])?;
        assert_eq!(
            compare_unit(unit, &rows)?,
            [MissingUnitDrops, Rejected(1), Rejected(2)]
        );
        let (point, parameter, origin) = rows[0].drops[0];
        let (call, _, other, moved, _) = rows[1].moves[0];
        let wrong_exit =
            UnitDropPoint::AfterStatement(function_block(&unit.function("repeatedMove")?)?);
        // 截出的 take 仍在原位置。数值相同的字节区间不能抵消另一份 SourceMap 的身份。
        let [foreign] = with_source(isolated_source(), |other| references(other, &["take"]))?
            .try_into()
            .map_err(|_| "expected the isolated take row")?;
        assert_eq!(bytes(foreign.drops[0].2), bytes(origin));
        for damaged in [
            vec![],
            vec![(point, parameter, origin); 2],
            vec![(point, other, origin)],
            vec![(point, parameter, moved)],
            vec![(UnitDropPoint::AfterExpression(call), parameter, origin)],
            vec![(wrong_exit, parameter, origin)],
            foreign.drops,
        ] {
            rows[0].drops = damaged;
            assert!(
                compare_unit(unit, &rows).is_err(),
                "unverified take lifetime: {:?}",
                rows[0].drops
            );
        }
        Ok(())
    })
}

#[test]
fn matching_zero_drops_cannot_hide_an_entire_missing_lifetime() -> Result<(), String> {
    with_source(ACCEPTED, |unit| {
        let body = unit.function("reinitialize")?;
        let mut projection = projected(unit, &body)?;
        check(unit, &body, &projection)?;
        projection.input.blocks[0].statements.truncate(2);
        projection.input.callees.truncate(1);
        assert!(
            check(unit, &body, &projection).is_err(),
            "second initialization and its handoff vanished"
        );
        Ok(())
    })
}

#[test]
fn ordered_rejections_require_move_and_formal_in_their_roles() -> Result<(), String> {
    with_source(REJECTED, |unit| {
        let mut rows = references(unit, &["take", "repeatedMove", "interleavedErrors"])?;
        let original = rows[2].errors.clone();
        let faults: [fn(&mut Vec<Diagnostic>); 6] = [
            |errors| errors.swap(0, 1),
            |errors| errors[0].0 = "L0135",
            |errors| errors[0].1.end += 1,
            |errors| errors[0].2 = errors[1].2,
            |errors| {
                let (_, _, origin, formal) = &mut errors[0];
                std::mem::swap(origin, formal)
            },
            |errors| {
                errors.pop();
            },
        ];
        compare_unit(unit, &rows)?;
        for change in faults {
            rows[2].errors.clone_from(&original);
            change(&mut rows[2].errors);
            assert!(compare_unit(unit, &rows).is_err());
        }
        Ok(())
    })
}

#[test]
fn equal_counts_cannot_hide_a_duplicate_delivery_or_wrong_drop_origin() -> Result<(), String> {
    with_source(ACCEPTED, |unit| {
        let mut rows = references(
            unit,
            &["take", "consumeWhole", "reinitialize", "multipleLocals"],
        )?;
        compare_unit(unit, &rows)?;
        let second = rows[2].moves[1];
        rows[2].moves[1] = rows[2].moves[0];
        assert!(compare_unit(unit, &rows).is_err());
        rows[2].moves[1] = second;
        let drops = rows[3].drops.clone();
        rows[3].drops[2].2 = drops[1].2;
        assert!(compare_unit(unit, &rows).is_err());
        rows[3].drops = drops;
        rows[3].drops.remove(0);
        assert!(compare_unit(unit, &rows).is_err());
        Ok(())
    })
}

#[test]
fn malformed_input_and_a_different_same_typed_owner_cannot_pass() -> Result<(), String> {
    with_source(REJECTED, |unit| {
        let body = unit.function("interleavedErrors")?;
        let mut projection = projected(unit, &body)?;
        check(unit, &body, &projection)?;
        let Op::CallUnit { arguments, .. } = &mut projection.input.blocks[0].statements[2].op
        else {
            return Err("expected a call".into());
        };
        arguments[0].local = 1;
        assert!(check(unit, &body, &projection).is_err());
        let mut projection = projected(unit, &body)?;
        projection.input.source_len = 0;
        assert!(check(unit, &body, &projection).is_err());
        Ok(())
    })
}

#[test]
fn same_signature_does_not_identify_the_selected_declaration() -> Result<(), String> {
    let changed =
        ACCEPTED.replace("    take(h)", "    give(h)") + "\nfun give(own h: Handle): Unit {}\n";
    with_source(&changed, |unit| {
        let body = unit.function("consumeWhole")?;
        let projection = projected(unit, &body)?;
        assert!(linear_diagnostics(&projection.input).unwrap().is_empty());
        assert_eq!(
            check(unit, &body, &projection).err().as_deref(),
            Some("different call, formal or owner")
        );
        Ok(())
    })
}

#[test]
fn repeated_rejections_keep_the_successful_move_of_the_new_value() -> Result<(), String> {
    let source = ACCEPTED.replace(
        "h = Handle(2)\n    take(h)",
        "h = Handle(2)\n    take(h)\n    take(h)\n    take(h)",
    );
    with_source(&source, |unit| {
        let rows = references(unit, &["reinitialize"])?;
        let [old, new] = rows[0].moves.as_slice() else {
            return Err("expected one successful handoff per initialization".into());
        };
        let [first, second] = rows[0].errors.as_slice() else {
            return Err("expected two subsequent rejections".into());
        };
        assert!(
            old.3.end() < new.3.start()
                && new.3.end() < first.1.start
                && first.1.end < second.1.start
        );
        assert_eq!([first.2, second.2], [bytes(new.3); 2]);
        assert_eq!(compare_unit(unit, &rows)?, [Rejected(2)]);
        Ok(())
    })
}

#[path = "unit_review.rs"]
mod unit_review;

#[path = "call_targets.rs"]
mod call_targets;
