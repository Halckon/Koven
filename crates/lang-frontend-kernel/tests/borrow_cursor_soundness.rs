//! 只读 `borrow var` 游标（SPEC-1381 候选规则，未启用）的可靠性对照。
//!
//! 小语言的程序体为 `borrow var cur = list.head` 之后的语句序列。一侧按候选规则放置终止点并交给内核；
//! 另一侧用具体语义解释：对根的独占借用使之前取得的引用全部悬空，任何路径上读取悬空引用即不可靠。
//! 解释器的状态有限，按“语句位置 + 状态”去重后覆盖任意次循环，不限制迭代次数。
//! 内核接受的程序不得有悬空读取；故意放错终止点或漏掉规则的宿主必须被同一对照发现。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement,
    TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;
use std::collections::HashSet;

const LIST: usize = 0;
const OTHER: usize = 1;
const CUR: usize = 0;
const OLD: usize = 1;

/// 换绑的右侧来源。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum From {
    /// `cur.next`。
    Cur,
    /// `old.next`，`old` 为派生的 `borrow val`。
    Old,
    /// `list.head`。
    List,
    /// `other.head`，不同根。
    Other,
    /// `next(cur, bump(&list))`：先交付旧值，再改写根，最后由被调方读取旧值。
    CurAcrossBump,
}

#[derive(Clone, Debug)]
enum Stmt {
    ReadCur,
    ReadOld,
    /// `borrow val old = cur`，每个程序至多一处。
    BindOld,
    Rebind(From),
    /// `bump(&list)` 或 `bump(&other)`。
    Bump(usize),
    /// 条件是否读取 `cur`（`while (cur != null)`）。
    While(bool, Vec<Stmt>),
    If(Vec<Stmt>),
    Break,
    Continue,
    Return,
}

/// 宿主放置终止点的方式。`Rule` 为候选规则，其余各漏掉一条。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Host {
    Rule,
    /// 不检查换绑来源的根。
    IgnoreRoot,
    /// 派生的 `borrow val` 不另持 loan。
    AliasWithoutLoan,
}

fn mentions(stmt: &Stmt, borrow: usize) -> bool {
    match stmt {
        Stmt::ReadCur => borrow == CUR,
        Stmt::ReadOld => borrow == OLD,
        Stmt::BindOld => true,
        // 换绑本身提到游标；右侧是 `old` 时也提到别名。
        Stmt::Rebind(from) => borrow == CUR || *from == From::Old,
        Stmt::While(reads, body) => {
            *reads && borrow == CUR || body.iter().any(|stmt| mentions(stmt, borrow))
        }
        Stmt::If(body) => body.iter().any(|stmt| mentions(stmt, borrow)),
        Stmt::Bump(_) | Stmt::Break | Stmt::Continue | Stmt::Return => false,
    }
}

/// 把程序投影成内核输入。
struct Lower {
    host: Host,
    blocks: Vec<Block>,
    current: usize,
    /// 仍持有的借用。
    open: Vec<usize>,
    /// 外层循环的（条件块，出口块，进入循环体时已持有的借用数）。
    loops: Vec<(usize, usize, usize)>,
    pos: usize,
}

impl Lower {
    fn new(host: Host) -> Self {
        let mut lower = Self {
            host,
            blocks: Vec::new(),
            current: 0,
            open: Vec::new(),
            loops: Vec::new(),
            pos: 1,
        };
        lower.fresh();
        lower
    }

    fn fresh(&mut self) -> usize {
        self.blocks.push(Block {
            statements: Vec::new(),
            edge: Edge::Return,
            span: Span { start: 0, end: 1 },
        });
        self.blocks.len() - 1
    }

    fn push(&mut self, op: Op) {
        let span = Span {
            start: self.pos,
            end: self.pos + 1,
        };
        self.pos += 1;
        self.blocks[self.current]
            .statements
            .push(Statement { op, span });
    }

    fn arg(&self, local: usize) -> Argument {
        Argument {
            local,
            span: Span {
                start: self.pos,
                end: self.pos + 1,
            },
            field: None,
            element: None,
            receiver: false,
            name: None,
        }
    }

    fn open(&mut self, borrow: usize) {
        let source = self.arg(LIST);
        self.push(Op::BorrowOpen {
            borrow,
            source,
            tail: Box::default(),
            kind: BorrowKind::Shared,
        });
        self.open.push(borrow);
    }

    fn close(&mut self, borrow: usize) {
        self.push(Op::BorrowClose(borrow));
        self.open.retain(|&held| held != borrow);
    }

    /// 只在仍持有时发出读取；漏规则的宿主可能已提前关闭。
    fn read(&mut self, borrow: usize) {
        if self.open.contains(&borrow) {
            self.push(Op::BorrowUse(borrow));
        }
    }

    fn bump(&mut self, root: usize) {
        let argument = self.arg(root);
        self.push(Op::CallUnit {
            callee: 0,
            arguments: vec![argument],
            reserved_receiver: false,
        });
    }

    /// 跳出边：关闭进入时之后新开启的借用，不改变当前路径以外的持有。
    fn leave(&mut self, keep: usize, edge: Edge) {
        for borrow in self.open.clone().split_off(keep).into_iter().rev() {
            self.push(Op::BorrowClose(borrow));
        }
        self.blocks[self.current].edge = edge;
    }

    /// 顺序投影一个语句块，返回末尾是否可达。`entered` 之后开启的借用属于本块，在最后一次提到它的
    /// 语句之后结束；含循环的语句以整个循环为准，外层借用不在本块内提前结束。
    fn sequence(&mut self, body: &[Stmt], entered: usize) -> bool {
        self.end_dead(entered, body);
        body.iter().enumerate().all(|(index, stmt)| {
            let reachable = self.stmt(stmt);
            if reachable {
                self.end_dead(entered, &body[index + 1..]);
            }
            reachable
        })
    }

    fn end_dead(&mut self, entered: usize, rest: &[Stmt]) {
        for borrow in self.open.clone().split_off(entered).into_iter().rev() {
            if !rest.iter().any(|stmt| mentions(stmt, borrow)) {
                self.close(borrow);
            }
        }
    }

    fn stmt(&mut self, stmt: &Stmt) -> bool {
        match stmt {
            Stmt::ReadCur => self.read(CUR),
            Stmt::ReadOld => self.read(OLD),
            Stmt::BindOld => {
                self.read(CUR);
                if self.host != Host::AliasWithoutLoan {
                    self.open(OLD);
                }
            }
            Stmt::Rebind(from) => {
                match from {
                    From::Old => self.read(OLD),
                    From::Cur => self.read(CUR),
                    From::CurAcrossBump => {
                        self.read(CUR);
                        self.bump(LIST);
                    }
                    From::List | From::Other => {}
                }
                let root = if *from == From::Other && self.host != Host::IgnoreRoot {
                    OTHER
                } else {
                    LIST
                };
                if self.open.contains(&CUR) {
                    let source = self.arg(root);
                    self.push(Op::BorrowRebind {
                        borrow: CUR,
                        source,
                    });
                }
            }
            Stmt::Bump(root) => self.bump(*root),
            Stmt::While(reads, body) => {
                let (head, inner, exit) = (self.fresh(), self.fresh(), self.fresh());
                self.blocks[self.current].edge = Edge::Goto(head);
                self.current = head;
                if *reads {
                    self.read(CUR);
                }
                self.blocks[head].edge = Edge::Branch(inner, exit);
                let held = self.open.clone();
                self.loops.push((head, exit, held.len()));
                self.current = inner;
                if self.sequence(body, held.len()) {
                    self.blocks[self.current].edge = Edge::Goto(head);
                }
                self.loops.pop();
                self.open = held;
                self.current = exit;
            }
            Stmt::If(body) => {
                let (inner, exit) = (self.fresh(), self.fresh());
                self.blocks[self.current].edge = Edge::Branch(inner, exit);
                let held = self.open.clone();
                self.current = inner;
                if self.sequence(body, held.len()) {
                    self.blocks[self.current].edge = Edge::Goto(exit);
                }
                self.open = held;
                self.current = exit;
            }
            Stmt::Break => {
                let (_, exit, keep) = self.loops[self.loops.len() - 1];
                self.leave(keep, Edge::Goto(exit));
                return false;
            }
            Stmt::Continue => {
                let (head, _, keep) = self.loops[self.loops.len() - 1];
                self.leave(keep, Edge::Goto(head));
                return false;
            }
            Stmt::Return => {
                self.leave(0, Edge::Return);
                return false;
            }
        }
        true
    }

    fn finish(mut self, body: &[Stmt]) -> Input {
        self.push(Op::Init(LIST));
        self.push(Op::Init(OTHER));
        self.open(CUR);
        self.sequence(body, 0);
        let local = Local {
            ty: 0,
            mutable: true,
            scoped: false,
            root: Root::Owned,
        };
        Input {
            source_len: self.pos + 1,
            types: vec![TypeClass::PureMoveOnly],
            locals: vec![local; 2],
            callees: vec![vec![Parameter {
                ty: 0,
                mode: Mode::Inout,
            }]],
            blocks: self.blocks,
            entry: 0,
        }
    }
}

/// 引用是否仍指向有效存储，及其所属的根。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Ref {
    root: usize,
    valid: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Heap {
    cur: Ref,
    old: Option<Ref>,
}

impl Heap {
    fn bump(&mut self, root: usize) {
        for reference in std::iter::once(&mut self.cur).chain(self.old.as_mut()) {
            reference.valid &= reference.root != root;
        }
    }
}

/// 一段语句在所有路径上的结局。
#[derive(Default)]
struct Outcome {
    next: HashSet<Heap>,
    breaks: HashSet<Heap>,
    continues: HashSet<Heap>,
    dangling: bool,
}

fn run(body: &[Stmt], entry: HashSet<Heap>) -> Outcome {
    let mut out = Outcome {
        next: entry,
        ..Outcome::default()
    };
    for stmt in body {
        let states = std::mem::take(&mut out.next);
        match stmt {
            Stmt::While(reads, body) => {
                let mut seen = HashSet::new();
                let mut pending = states;
                while !pending.is_empty() {
                    let fresh: HashSet<_> = pending.difference(&seen).copied().collect();
                    seen.extend(&fresh);
                    out.dangling |= *reads && fresh.iter().any(|heap| !heap.cur.valid);
                    let round = run(body, fresh);
                    out.dangling |= round.dangling;
                    out.next.extend(round.breaks);
                    pending = round.next.union(&round.continues).copied().collect();
                    pending.retain(|heap| !seen.contains(heap));
                }
                out.next.extend(seen);
            }
            Stmt::If(body) => {
                let arm = run(body, states.clone());
                out.dangling |= arm.dangling;
                out.breaks.extend(arm.breaks);
                out.continues.extend(arm.continues);
                out.next = states;
                out.next.extend(arm.next);
            }
            Stmt::Break => out.breaks.extend(states),
            Stmt::Continue => out.continues.extend(states),
            Stmt::Return => {}
            simple => {
                for mut heap in states {
                    out.dangling |= step(simple, &mut heap);
                    out.next.insert(heap);
                }
            }
        }
    }
    out
}

/// 执行一条简单语句，返回是否读取了悬空引用。
fn step(stmt: &Stmt, heap: &mut Heap) -> bool {
    let head = |root| Ref { root, valid: true };
    match stmt {
        Stmt::ReadCur => !heap.cur.valid,
        Stmt::ReadOld => !heap.old.expect("别名在作用域内").valid,
        Stmt::BindOld => {
            heap.old = Some(heap.cur);
            !heap.cur.valid
        }
        Stmt::Bump(root) => {
            heap.bump(*root);
            false
        }
        Stmt::Rebind(from) => {
            let before = match from {
                From::Cur | From::CurAcrossBump => heap.cur,
                From::Old => heap.old.expect("别名在作用域内"),
                From::List => head(LIST),
                From::Other => head(OTHER),
            };
            let mut dangling = !before.valid;
            heap.cur = before;
            if *from == From::CurAcrossBump {
                heap.bump(LIST);
                dangling |= !heap.cur.valid;
            }
            dangling
        }
        _ => unreachable!("控制语句由 run 处理"),
    }
}

fn dangles(body: &[Stmt]) -> bool {
    let cur = Ref {
        root: LIST,
        valid: true,
    };
    run(body, HashSet::from([Heap { cur, old: None }])).dangling
}

fn accepted(host: Host, body: &[Stmt]) -> bool {
    match check_flow(Lower::new(host).finish(body)) {
        Ok(()) => true,
        Err(Failure::Reject { .. }) => false,
        // 漏规则的宿主可能产生无效序列，不算接受；候选规则不得如此。
        Err(error) => {
            assert_ne!(host, Host::Rule, "{body:?}: {error:?}");
            false
        }
    }
}

/// 生成时的上下文：是否在循环内、别名是否在作用域内、整个程序是否已声明过别名。
#[derive(Clone, Copy)]
struct Scope {
    in_loop: bool,
    old: bool,
    declared: bool,
}

/// 生成恰好 `size` 个节点的语句序列，连同其末尾的上下文。跳转只出现在序列末尾。
fn sequences(size: usize, scope: Scope, out: &mut Vec<(Vec<Stmt>, Scope)>) {
    if size == 0 {
        out.push((Vec::new(), scope));
        return;
    }
    let mut simple = vec![
        Stmt::ReadCur,
        Stmt::Bump(LIST),
        Stmt::Bump(OTHER),
        Stmt::Rebind(From::Cur),
        Stmt::Rebind(From::List),
        Stmt::Rebind(From::Other),
        Stmt::Rebind(From::CurAcrossBump),
    ];
    if scope.old {
        simple.extend([Stmt::ReadOld, Stmt::Rebind(From::Old)]);
    }
    if !scope.declared {
        simple.push(Stmt::BindOld);
    }
    let mut heads: Vec<(Stmt, usize, Scope)> = simple
        .into_iter()
        .map(|stmt| {
            let bound = matches!(stmt, Stmt::BindOld);
            let next = Scope {
                old: scope.old || bound,
                declared: scope.declared || bound,
                ..scope
            };
            (stmt, 1, next)
        })
        .collect();
    for inner in 1..size {
        for is_while in [true, false] {
            let entry = Scope {
                in_loop: is_while || scope.in_loop,
                ..scope
            };
            let mut bodies = Vec::new();
            sequences(inner, entry, &mut bodies);
            for (body, end) in bodies {
                // 别名只在声明它的块内可见，但不得再次声明。
                let next = Scope {
                    declared: end.declared,
                    ..scope
                };
                if is_while {
                    heads.push((Stmt::While(true, body.clone()), inner + 1, next));
                    heads.push((Stmt::While(false, body), inner + 1, next));
                } else {
                    heads.push((Stmt::If(body), inner + 1, next));
                }
            }
        }
    }
    for (head, used, next) in heads {
        let mut rests = Vec::new();
        sequences(size - used, next, &mut rests);
        for (rest, end) in rests {
            let mut all = vec![head.clone()];
            all.extend(rest);
            out.push((all, end));
        }
    }
    if size == 1 {
        out.push((vec![Stmt::Return], scope));
        if scope.in_loop {
            out.push((vec![Stmt::Break], scope));
            out.push((vec![Stmt::Continue], scope));
        }
    }
}

fn programs(size: usize) -> Vec<Vec<Stmt>> {
    let scope = Scope {
        in_loop: false,
        old: false,
        declared: false,
    };
    let mut out = Vec::new();
    sequences(size, scope, &mut out);
    out.into_iter().map(|(body, _)| body).collect()
}

fn any(body: &[Stmt], find: fn(&Stmt) -> bool) -> bool {
    body.iter().any(|stmt| {
        find(stmt)
            || match stmt {
                Stmt::While(_, body) | Stmt::If(body) => any(body, find),
                _ => false,
            }
    })
}

#[test]
fn accepted_programs_never_read_through_a_dangling_cursor_or_alias() {
    let (mut accepts, mut rejects, mut dangling) = (0, 0, 0);
    for size in 1..=4 {
        for body in programs(size) {
            let bad = dangles(&body);
            dangling += usize::from(bad);
            if accepted(Host::Rule, &body) {
                accepts += 1;
                assert!(!bad, "内核接受了悬空读取：{body:?}");
            } else {
                rejects += 1;
                // 拒绝只能来自改写根或不同根换绑，不能来自换绑、别名、循环或跳转本身。
                assert!(
                    any(&body, |stmt| matches!(
                        stmt,
                        Stmt::Bump(_) | Stmt::Rebind(From::Other | From::CurAcrossBump)
                    )),
                    "没有冲突访问却被拒绝：{body:?}"
                );
            }
        }
    }
    // 防止生成器或对照退化成空检查。
    println!("accepts={accepts} rejects={rejects} dangling={dangling}");
    assert!(accepts > 1000 && rejects > 1000 && dangling > 1000);
}

#[test]
fn the_comparison_detects_each_dropped_rule() {
    for host in [Host::IgnoreRoot, Host::AliasWithoutLoan] {
        let unsound = (1..=4)
            .flat_map(programs)
            .find(|body| accepted(host, body) && dangles(body));
        assert!(unsound.is_some(), "{host:?} 未被对照发现");
    }
}
