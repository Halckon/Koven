//! 资源图展开 own 形参的存储期。动态实例来自内核重放，回调与输出次序单独按源码核对。
use super::{Call, Program, Span, UnitExpressionId as Id, UnitSymbolId, flow_paths, host};
use lang_frontend::type_checking::CompilationUnitTypes;
use lang_frontend_kernel::{
    cleanup::{
        flow_flags,
        trace::{Disposition, Replay},
    },
    input::{
        Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span as Bytes, Statement,
        TypeClass,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Construct(Id),
    Enter(Call),
    Capture(Id),
    Invoke(Id),
    Return(Id),
    EndCapture(Id),
    Drop(UnitSymbolId, Bytes),
    JumpOutput,
    TailOutput,
    Back(Option<Id>),
}

use Action::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Event {
    pub(super) run: Id,
    pub(super) root: UnitSymbolId,
    pub(super) occurrence: usize,
    pub(super) action: Action,
}

#[derive(Clone)]
pub(super) struct Trace<'a> {
    typed: &'a CompilationUnitTypes,
    pub(super) events: Vec<Event>,
}

fn end(span: Span) -> Bytes {
    Bytes {
        start: span.end(),
        end: span.end(),
    }
}

const ENTRY: usize = 0;
const HEADER: usize = 1;
const CREATE: usize = 2;
const GIVE: usize = 3;
const SHARE: usize = 4;
const GUARD: usize = 5;
const JUMP: usize = 6;
const FALL: usize = 7;
const EXIT: usize = 8;

impl<'a> Program<'a> {
    fn bytes(&self, id: Id) -> Result<Bytes, String> {
        self.f
            .expression(id.expression())
            .map(|n| host::bytes(n.span()))
    }

    // 只有本轮根与选定调用的 own 形参有资源槽。借用调用仅共享访问本轮根。
    fn graph(&self, slots: &[UnitSymbolId]) -> Result<Input, String> {
        use Edge::{Branch, Goto};
        let f = self.f;
        let slot = |symbol| {
            slots
                .iter()
                .position(|s| *s == symbol)
                .ok_or("unbound resource")
        };
        let from = slot(f.named_symbol(self.take.argument.expression())?)?;
        let to = slot(self.take.parameter)?;
        let root = slot(self.root)?;
        let init = self.bytes(self.init)?;
        let give = self.bytes(self.take.site)?;
        let read = self.bytes(self.read.site)?;
        let jump = self.bytes(self.jump)?;
        let finish = end(self.scope);
        let callee_end = end(f.statement(self.take.body)?.span());
        let step = |op, span| Statement { op, span };
        let block = |span, statements, edge| Block {
            span,
            statements,
            edge,
        };
        let access = Op::CallUnit {
            callee: 0,
            arguments: vec![Argument {
                local: slot(f.named_symbol(self.read.argument.expression())?)?,
                span: self.bytes(self.read.argument)?,
                field: None,
                element: None,
                receiver: false,
                name: None,
            }],
            reserved_receiver: false,
        };
        Ok(Input {
            source_len: self.source_len,
            types: vec![TypeClass::LexicalResource],
            locals: vec![
                Local {
                    ty: 0,
                    mutable: false,
                    scoped: true,
                    root: Root::Owned
                };
                slots.len()
            ],
            callees: vec![vec![Parameter {
                ty: 0,
                mode: Mode::Shared,
            }]],
            entry: ENTRY,
            blocks: vec![
                block(host::bytes(self.scope), vec![], Goto(HEADER)),
                block(host::bytes(self.header), vec![], Branch(CREATE, EXIT)),
                block(
                    self.bytes(self.split)?,
                    vec![
                        step(Op::StorageLive(root), init),
                        step(Op::Init(root), init),
                    ],
                    Branch(GIVE, SHARE),
                ),
                block(
                    give,
                    vec![
                        step(Op::StorageLive(to), host::bytes(self.take.formal)),
                        step(Op::BindOwn { from, to }, self.bytes(self.take.argument)?),
                        step(Op::StorageDead(to), callee_end),
                    ],
                    Goto(GUARD),
                ),
                block(
                    self.bytes(self.invoke.site)?,
                    vec![step(access, read)],
                    Goto(GUARD),
                ),
                block(host::bytes(self.jump_test), vec![], Branch(JUMP, FALL)),
                block(jump, vec![step(Op::StorageDead(root), jump)], Goto(HEADER)),
                block(
                    finish,
                    vec![step(Op::StorageDead(root), finish)],
                    Goto(HEADER),
                ),
                block(
                    end(f.statement(self.runs[0].0.body)?.span()),
                    vec![],
                    Edge::Return,
                ),
            ],
        })
    }

    pub(super) fn replay(&self) -> Result<Trace<'a>, String> {
        self.replay_with(&[self.root, self.take.parameter])
    }

    // 内核只要求路径沿某条合法边前进。须先用源码核销两臂顺序与所有静态操作，
    // 包括没有进入的块和不会产生析构事件的空槽关闭。
    fn check_graph(&self, slots: &[UnitSymbolId; 2], input: &Input) -> Result<(), String> {
        let [entry, header, create, give, share, guard, jump, fall, exit] = input.blocks.as_slice()
        else {
            return Err("incomplete or extra loop blocks".into());
        };
        if input.source_len != self.source_len
            || input.types != [TypeClass::LexicalResource]
            || input.locals.len() != slots.len()
            || input
                .locals
                .iter()
                .any(|s| s.ty != 0 || !s.scoped || s.mutable || s.root != Root::Owned)
            || input.callees.len() != 1
        {
            return Err("different resource or call tables".into());
        }
        if input.entry != ENTRY
            || !matches!(entry.edge, Edge::Goto(HEADER))
            || !matches!(header.edge, Edge::Branch(CREATE, EXIT))
            || !matches!(create.edge, Edge::Branch(GIVE, SHARE))
            || !matches!(give.edge, Edge::Goto(GUARD))
            || !matches!(share.edge, Edge::Goto(GUARD))
            || !matches!(guard.edge, Edge::Branch(JUMP, FALL))
            || !matches!(jump.edge, Edge::Goto(HEADER))
            || !matches!(fall.edge, Edge::Goto(HEADER))
            || !matches!(exit.edge, Edge::Return)
        {
            return Err("different loop entry, branch order or exit".into());
        }
        if entry.span != host::bytes(self.scope)
            || header.span != host::bytes(self.header)
            || create.span != self.bytes(self.split)?
            || give.span != self.bytes(self.take.site)?
            || share.span != self.bytes(self.invoke.site)?
            || guard.span != host::bytes(self.jump_test)
            || jump.span != self.bytes(self.jump)?
            || fall.span != end(self.scope)
            || exit.span != end(self.f.statement(self.runs[0].0.body)?.span())
            || [entry, header, guard, exit]
                .iter()
                .any(|b| !b.statements.is_empty())
        {
            return Err("different block source or unexpected control effect".into());
        }
        let [open, init] = create.statements.as_slice() else {
            return Err("expected one iteration-local construction".into());
        };
        let Op::Init(root) = init.op else {
            return Err("missing initialization".into());
        };
        if slots.get(root) != Some(&self.root)
            || !matches!(open.op, Op::StorageLive(i) if i == root)
            || open.span != init.span
            || init.span != self.bytes(self.init)?
        {
            return Err("different constructed root or site".into());
        }
        let [formal, bind, close] = give.statements.as_slice() else {
            return Err("expected only one own argument and its cleanup".into());
        };
        let Op::BindOwn { from, to } = bind.op else {
            return Err("missing own binding".into());
        };
        if from != root
            || slots.get(to) != Some(&self.take.parameter)
            || !matches!(formal.op, Op::StorageLive(i) if i == to)
            || !matches!(close.op, Op::StorageDead(i) if i == to)
            || formal.span != host::bytes(self.take.formal)
            || bind.span != self.bytes(self.take.argument)?
            || close.span != end(self.f.statement(self.take.body)?.span())
        {
            return Err("different own argument, parameter or cleanup".into());
        }
        for back in [jump, fall] {
            if !matches!(back.statements.as_slice(), [s] if s.span == back.span
                && matches!(s.op, Op::StorageDead(i) if i == root))
            {
                return Err("expected the iteration root to close on each backedge".into());
            }
        }
        let [read] = share.statements.as_slice() else {
            return Err("missing shared access".into());
        };
        let Op::CallUnit {
            callee,
            arguments,
            reserved_receiver: false,
        } = &read.op
        else {
            return Err("expected a direct shared call".into());
        };
        let ([arg], Some([formal])) = (
            arguments.as_slice(),
            input.callees.get(*callee).map(Vec::as_slice),
        ) else {
            return Err("expected a unary access".into());
        };
        if read.span != self.bytes(self.read.site)?
            || arg.span != self.bytes(self.read.argument)?
            || arg.local != root
            || formal.ty != 0
            || formal.mode != Mode::Shared
            || arg.receiver
            || arg.name.is_some()
            || arg.field.is_some()
            || arg.element.is_some()
        {
            return Err("different captured root or access site".into());
        }
        Ok(())
    }

    pub(super) fn replay_with(&self, slots: &[UnitSymbolId; 2]) -> Result<Trace<'a>, String> {
        self.replay_input(slots, &self.graph(slots)?)
    }

    fn replay_input(&self, slots: &[UnitSymbolId; 2], input: &Input) -> Result<Trace<'a>, String> {
        self.check_graph(slots, input)?;
        let replay = Replay::new(input).map_err(|e| format!("{e:?}"))?;
        let flags = flow_flags(input).map_err(|e| format!("{e:?}"))?;
        let mut events = vec![];
        for (run, jump_at) in self.runs {
            let mut path = vec![ENTRY, HEADER];
            let mut give = self.first_own;
            let mut index = 0;
            while index < self.limit {
                path.extend([CREATE, if give { GIVE } else { SHARE }, GUARD]);
                give = !give;
                index += 1;
                path.extend([if index == jump_at { JUMP } else { FALL }, HEADER]);
            }
            path.push(EXIT);
            let drops = replay.replay(&path).map_err(|e| format!("{e:?}"))?;
            if !flow_paths::matches_events(input, &flags, &path, &drops) {
                return Err("cleanup flags disagree with resource replay".into());
            }
            if drops.len() != self.limit {
                return Err("expected a unique cleanup per iteration".into());
            }
            let visits = path.split(|&b| b == HEADER).skip(1);
            for (round, drop) in visits.zip(drops) {
                let &[CREATE, arm, GUARD, back] = round else {
                    return Err("expected a complete iteration".into());
                };
                let site = drop.instance.site;
                let init = &input.blocks[site.block].statements[site.init_index];
                let Op::Init(local) = init.op else {
                    return Err("not a fresh resource".into());
                };
                let occurrence = drop.instance.occurrence;
                if site.block != CREATE || drop.disposition != Disposition::StorageDead {
                    return Err("missing iteration storage cleanup".into());
                }
                let close = &input.blocks[path[drop.step]].statements[drop.statement];
                let dispose = Drop(slots[drop.owner], close.span);
                let mut emit = |action| {
                    events.push(Event {
                        run: run.site,
                        root: slots[local],
                        occurrence,
                        action,
                    })
                };
                emit(Construct(self.init));
                let exit = if arm == GIVE { GIVE } else { back };
                if path[drop.step] != exit {
                    return Err("different exit for this instance".into());
                }
                if arm == GIVE {
                    emit(Enter(self.take));
                    emit(dispose);
                    emit(Return(self.take.site));
                } else {
                    emit(Capture(self.invoke.argument));
                    emit(Enter(self.invoke));
                    emit(Invoke(self.indirect));
                    emit(Enter(self.read));
                    emit(Return(self.read.site));
                    emit(Return(self.indirect));
                    emit(Return(self.invoke.site));
                    emit(EndCapture(self.invoke.argument));
                }
                let jumping = back == JUMP;
                if self.tail_first {
                    emit(TailOutput);
                }
                if jumping {
                    emit(JumpOutput);
                } else if !self.tail_first {
                    emit(TailOutput);
                }
                if arm == SHARE {
                    emit(dispose);
                }
                emit(Back(jumping.then_some(self.jump)));
            }
        }
        Ok(Trace {
            typed: self.f.typed,
            events,
        })
    }

    /// 从入口实参与奇偶轮次独立确定控制流。只在整条动作序列核销后输出各次打印。
    pub(super) fn verify(&self, trace: &Trace<'_>) -> Result<String, String> {
        if !trace.typed.is_same_analysis(self.f.typed) {
            return Err("different analysis".into());
        }
        let mut events = trace.events.iter();
        let mut lines = vec![];
        for (index, (run, jump_at)) in self.runs.into_iter().enumerate() {
            if index != 0 {
                lines.push(self.separator.to_owned());
            }
            for generation in 0..self.limit {
                let occurrence = generation + 1;
                let mut require = |action| -> Result<(), String> {
                    let expected = Event {
                        run: run.site,
                        root: self.root,
                        occurrence,
                        action,
                    };
                    let actual = events.next();
                    if actual != Some(&expected) {
                        return Err(format!("expected {expected:?}, found {actual:?}"));
                    }
                    Ok(())
                };
                require(Construct(self.init))?;
                let moved = generation.is_multiple_of(2) == self.first_own;
                let drop_line = || format!("{}{generation}", self.drop_prefix);
                if moved {
                    require(Enter(self.take))?;
                    lines.push(self.transfer.to_owned());
                    require(Drop(
                        self.take.parameter,
                        end(self.f.statement(self.take.body)?.span()),
                    ))?;
                    lines.push(drop_line());
                    require(Return(self.take.site))?;
                } else {
                    require(Capture(self.invoke.argument))?;
                    require(Enter(self.invoke))?;
                    require(Invoke(self.indirect))?;
                    require(Enter(self.read))?;
                    lines.push(format!("{}{generation}", self.callback));
                    require(Return(self.read.site))?;
                    require(Return(self.indirect))?;
                    require(Return(self.invoke.site))?;
                    require(EndCapture(self.invoke.argument))?;
                }
                let jump = (occurrence == jump_at).then_some(self.jump);
                if jump.is_none() || self.tail_first {
                    require(TailOutput)?;
                    lines.push(self.tail.to_owned());
                }
                let at = if let Some(id) = jump {
                    require(JumpOutput)?;
                    lines.push(self.jump_line.to_owned());
                    self.bytes(id)?
                } else {
                    end(self.scope)
                };
                if !moved {
                    require(Drop(self.root, at))?;
                    lines.push(drop_line());
                }
                require(Back(jump))?;
            }
        }
        if events.next().is_some() {
            return Err("extra callback or cleanup".into());
        }
        Ok(lines.join("\n") + "\n")
    }
}

// 清理结果相同，回调体的共享访问已被删去。只看 StorageDead 无法发现。
#[test]
fn cleanup_cannot_substitute_for_a_shared_read() -> Result<(), String> {
    super::call_graph::with_source(super::SOURCE, |unit| {
        let p = super::source::read(unit)?;
        let slots = [p.root, p.take.parameter];
        let mut input = p.graph(&slots)?;
        input.blocks[SHARE].statements.clear();
        let attempt = p
            .replay_input(&slots, &input)
            .and_then(|trace| p.verify(&trace));
        assert_eq!(attempt.unwrap_err(), "missing shared access");
        Ok(())
    })
}

// 六次复审变异都保持了内核的合法资源去向，但违反真实源码的动作或控制流。
#[test]
fn a_valid_cleanup_does_not_authenticate_the_graph() -> Result<(), String> {
    super::call_graph::with_source(super::SOURCE, |unit| {
        let p = super::source::read(unit)?;
        let slots = [p.root, p.take.parameter];
        let graph = p.graph(&slots)?;
        let mut missed = vec![];
        for fault in [
            "extra read",
            "choice",
            "continue",
            "init",
            "argument",
            "formal",
        ] {
            let mut changed = graph.clone();
            match fault {
                "extra read" => changed.blocks[GIVE]
                    .statements
                    .insert(0, graph.blocks[SHARE].statements[0].clone()),
                "choice" => changed.blocks[CREATE].edge = Edge::Branch(SHARE, GIVE),
                "continue" => changed.blocks[GUARD].edge = Edge::Branch(FALL, JUMP),
                "init" => changed.blocks[CREATE].statements[1].span = p.bytes(p.jump)?,
                "argument" => changed.blocks[GIVE].statements[1].span = p.bytes(p.read.argument)?,
                "formal" => changed.blocks[GIVE].statements[0].span = host::bytes(p.read.formal),
                _ => unreachable!(),
            }
            assert!(Replay::new(&changed).is_ok(), "{fault}");
            if p.replay_input(&slots, &changed)
                .and_then(|trace| p.verify(&trace))
                .is_ok()
            {
                missed.push(fault);
            }
        }
        assert!(missed.is_empty(), "missed: {missed:?}");
        Ok(())
    })
}

// 即使两次调用都执行零轮，静态图各块的来源、操作和出口也必须完整。
#[test]
fn unvisited_and_incomplete_graphs_still_require_source_evidence() -> Result<(), String> {
    let text = super::SOURCE.replace("slot < 4", "slot < 0");
    super::call_graph::with_source(&text, |unit| {
        let p = super::source::read(unit)?;
        let slots = [p.take.parameter, p.root];
        let graph = p.graph(&slots)?;
        assert_eq!(p.verify(&p.replay_input(&slots, &graph)?)?, "reverse\n");
        assert!(p.replay_input(&[p.root, p.take.parameter], &graph).is_err());
        let reject = |edit: &dyn Fn(&mut Input)| {
            let mut input = graph.clone();
            edit(&mut input);
            assert!(p.replay_input(&slots, &input).is_err(), "{input:?}");
        };
        let unrelated = p.bytes(p.indirect)?;
        for (id, block) in graph.blocks.iter().enumerate() {
            reject(&|g| g.blocks.truncate(id));
            reject(&|g| g.blocks[id].span = unrelated);
            reject(&|g| g.blocks[id].edge = Edge::Goto(usize::MAX));
            reject(&|g| {
                g.blocks[id]
                    .statements
                    .push(graph.blocks[SHARE].statements[0].clone())
            });
            for i in 0..block.statements.len() {
                reject(&|g| g.blocks[id].statements[i].span = unrelated);
                reject(&|g| {
                    g.blocks[id].statements.remove(i);
                });
            }
        }
        reject(&|g| g.entry = HEADER);
        reject(&|g| g.source_len += 1);
        reject(&|g| g.blocks.push(graph.blocks[EXIT].clone()));
        reject(&|g| g.locals[0].mutable = true);
        reject(&|g| g.locals.clear());
        reject(&|g| g.types.push(TypeClass::LexicalResource));
        reject(&|g| g.callees.clear());
        reject(&|g| g.callees.push(graph.callees[0].clone()));
        reject(&|g| g.blocks[GIVE].statements[1].op = Op::Transfer { from: 1, to: 0 });
        reject(&|g| g.blocks[CREATE].statements[1].op = Op::Init(usize::MAX));
        reject(&|g| {
            let Op::CallUnit { arguments, .. } = &mut g.blocks[SHARE].statements[0].op else {
                unreachable!()
            };
            arguments[0].local = usize::MAX;
        });
        Ok(())
    })
}
