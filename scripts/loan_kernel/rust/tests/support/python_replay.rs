//! 两个离线 Rust 测试宿主共用同一条 Python 参考检查器入口。
use lang_frontend_kernel::cleanup::{self, ReturnFlagPlan};
use lang_frontend_kernel::input::{Edge, Input, Op};
use std::io::Write;
use std::process::{Command, Stdio};

pub(super) fn verify_flags(input: &Input, plan: &ReturnFlagPlan) -> String {
    for (&block, writes) in &plan.writes {
        assert!(block < input.blocks.len());
        assert!(writes.iter().all(|w| plan.flags.contains(&w.owner)));
    }
    for (&(block, index), old) in &plan.overwrites {
        let statement = input
            .blocks
            .get(block)
            .and_then(|b| b.statements.get(index));
        assert!(
            statement
                .is_some_and(|s| matches!(s.op, Op::ReplaceFresh(owner) | Op::ReplaceFrom { to: owner, .. } if owner == old.owner)),
            "覆盖动作未指向相同槽的赋值"
        );
        assert!(old.always_owned || plan.flags.contains(&old.owner));
    }
    for (&block, slots) in &plan.returns {
        assert!(matches!(input.blocks[block].edge, Edge::Return));
        assert!(
            slots
                .iter()
                .all(|s| s.always_owned || plan.flags.contains(&s.owner))
        );
    }
    query(input, Some(plan), "flag-plan")
}

pub(super) fn query(input: &Input, plan: Option<&ReturnFlagPlan>, query: &str) -> String {
    python_fixture(&fixture_json(input, plan), query)
}

// JSON 只携带枚举标签、布尔值和数字。Python 从这些已解析的字段构造自己的图。
fn fixture_json(input: &Input, plan: Option<&cleanup::ReturnFlagPlan>) -> String {
    assert!(
        input.locals.iter().all(|local| !local.scoped),
        "此对照只处理根槽"
    );
    let types = input
        .types
        .iter()
        .map(|ty| format!("\"{ty:?}\""))
        .collect::<Vec<_>>();
    let locals = input
        .locals
        .iter()
        .map(|l| format!("[{},{}]", l.ty, l.mutable))
        .collect::<Vec<_>>();
    let signatures = input
        .callees
        .iter()
        .map(|params| {
            let modes = params
                .iter()
                .map(|p| format!("\"{:?}\"", p.mode))
                .collect::<Vec<_>>();
            format!("[{}]", modes.join(","))
        })
        .collect::<Vec<_>>();
    let mut blocks = Vec::new();
    for (id, block) in input.blocks.iter().enumerate() {
        let mut statements = Vec::new();
        let mut writes = plan
            .and_then(|p| p.writes.get(&id))
            .into_iter()
            .flatten()
            .peekable();
        for (index, stmt) in block.statements.iter().enumerate() {
            // 右值移交先于覆盖计划。Python 按顺序核对占用情况，资源身份由 Rust 轨迹核对。
            if let Op::ReplaceFrom { source, .. } = stmt.op {
                assert!(plan.is_some(), "具名槽赋值仅接入 IR2 计划对照");
                statements.push(format!(
                    "[{},{},\"MoveRhs\",{}]",
                    source.span.start, source.span.end, source.local
                ));
            }
            if let Some(old) = plan.and_then(|p| p.overwrites.get(&(id, index))) {
                statements.push(format!(
                    "[{0},{0},\"Drop\",{1},{2}]",
                    stmt.span.end, old.owner, !old.always_owned
                ));
            }
            let op = match &stmt.op {
                Op::CallSharedFieldOwn { .. } => panic!("此整值重放桥不编码字段投影"),
                Op::BorrowOpen { .. }
                | Op::BorrowRebind { .. }
                | Op::BorrowUse(_)
                | Op::BorrowClose(_) => {
                    panic!("此整值重放桥不编码借用局部")
                }
                Op::Write(_) => panic!("此整值重放桥不编码写入"),
                Op::MoveCapture(_) => panic!("此整值重放桥不编码闭包捕获"),
                Op::MoveComponent { .. } => panic!("此整值重放桥不编码分量移出"),
                Op::Escape(_) => panic!("此整值重放桥不编码逃逸"),
                Op::ThreadCapture { .. } => panic!("此整值重放桥不编码跨线程捕获"),
                Op::CallUnit {
                    callee, arguments, ..
                } => {
                    let operands = arguments
                        .iter()
                        .map(|a| format!("[{},{},{}]", a.local, a.span.start, a.span.end))
                        .collect::<Vec<_>>();
                    format!("\"CallUnit\",{callee},[{}]", operands.join(","))
                }
                Op::StorageLive(_) | Op::StorageDead(_) | Op::BindOwn { .. } => {
                    panic!("根槽不支持显式存储边界")
                }
                Op::Init(id) => format!("\"Init\",{id}"),
                Op::ReplaceFresh(id) | Op::ReplaceFrom { to: id, .. } => format!("\"Assign\",{id}"),
                Op::Move(id) => format!("\"Move\",{id}"),
                Op::Transfer { from, to } => format!("\"Transfer\",{from},{to}"),
            };
            statements.push(format!("[{},{},{}]", stmt.span.start, stmt.span.end, op));
            while let Some(write) = writes.next_if(|w| w.statement == index) {
                statements.push(format!(
                    "[{0},{0},\"SetFlag\",{1},{2}]",
                    stmt.span.end, write.owner, write.owned
                ));
            }
        }
        assert!(
            writes.next().is_none(),
            "块 {id} 的标志写入不在原语句序列内"
        );
        if let Some(slots) = plan.and_then(|p| p.returns.get(&id)) {
            assert!(matches!(block.edge, Edge::Return));
            for slot in slots {
                statements.push(format!(
                    "[{0},{0},\"Drop\",{1},{2}]",
                    block.span.start, slot.owner, !slot.always_owned
                ));
            }
        }
        let edge = match block.edge {
            Edge::Return => "\"Return\"".to_owned(),
            Edge::Goto(id) => format!("\"Goto\",{id}"),
            Edge::Branch(left, right) => format!("\"Branch\",{left},{right}"),
        };
        blocks.push(format!(
            "[[{}],[{},{},{}]]",
            statements.join(","),
            block.span.start,
            block.span.end,
            edge
        ));
    }
    format!(
        "{{\"callees\":[{}],\"types\":[{}],\"locals\":[{}],\"entry\":{},\"blocks\":[{}]}}",
        signatures.join(","),
        types.join(","),
        locals.join(","),
        input.entry,
        blocks.join(","),
    )
}

fn python_fixture(fixture: &str, query: &str) -> String {
    let mut child = Command::new("python3")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.."))
        .args([
            "-B",
            "-m",
            "scripts.loan_kernel.rust.tests.replay_oracle",
            query,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("运行 Python 参考实现");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(fixture.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "Python 参考实现运行失败");
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}
