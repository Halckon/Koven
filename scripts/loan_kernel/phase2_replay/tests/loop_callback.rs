//! CB-02 循环交付与同步回调。先从同轮 Phase 2 源码求轨迹，再核对正式事实。
#[allow(dead_code)]
mod call_graph;
#[path = "host/deinit.rs"]
mod deinit;
#[allow(dead_code)]
#[path = "../../rust/tests/support/flow_paths.rs"]
mod flow_paths;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/main_output.rs"]
mod main_output;
#[path = "loop_callback/observe.rs"]
mod observe;
#[allow(dead_code)]
#[path = "host/source.rs"]
mod output_host;
#[allow(dead_code)]
#[path = "host/print.rs"]
mod print;
#[path = "loop_callback/replay.rs"]
mod replay;
#[path = "loop_callback/source.rs"]
mod source;

use call_graph::Unit;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{DeclarationId, UnitSymbolId},
    source::Span,
    type_checking::{UnitExpressionId, UnitTypeId},
};
use output_host::Source;

const SOURCE: &str = include_str!("loop_callback/cb02_conditional_owner_callback.ko");
const EXPECTED: &str = include_str!("loop_callback/cb02_conditional_owner_callback.stdout");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Call {
    site: UnitExpressionId,
    argument: UnitExpressionId,
    target: DeclarationId,
    parameter: UnitSymbolId,
    formal: Span,
    ty: UnitTypeId,
    body: StatementId,
}

struct Program<'a> {
    f: &'a Source<'a>,
    source_len: usize,
    runs: [(Call, usize); 2],
    root: UnitSymbolId,
    init: UnitExpressionId,
    split: UnitExpressionId,
    scope: Span,
    header: Span,
    jump_test: Span,
    jump: UnitExpressionId,
    limit: usize,
    first_own: bool,
    tail_first: bool,
    take: Call,
    invoke: Call,
    indirect: UnitExpressionId,
    read: Call,
    transfer: &'a str,
    callback: &'a str,
    drop_prefix: &'a str,
    jump_line: &'a str,
    tail: &'a str,
    separator: &'a str,
}

fn check(text: &str) -> Result<String, String> {
    call_graph::with_source(text, |unit| {
        let program = source::read(unit)?;
        let trace = program.replay()?;
        let output = program.verify(&trace)?;
        program.observe(unit)?;
        Ok(output)
    })
}

#[test]
fn original_handoffs_and_callbacks() -> Result<(), String> {
    assert_eq!(check(SOURCE)?, EXPECTED);
    Ok(())
}

#[test]
fn changing_the_selected_declaration_or_slot_order_uses_the_actual_binding() -> Result<(), String> {
    // 保留三个原名和原签名作为未选声明。若按名或声明序取目标，输出或回调体不符。
    let text = SOURCE
        .replace("consumeTicket", "give")
        .replace("observeTicket", "look")
        .replace("invokeTicket", "apply")
        .replace("runTickets", "rounds")
        .replace("slot", "iteration")
        .replace("item", "owned")
        .replace("generation", "serial")
        .replace("callback ", "reading ")
        .replace("drop ", "release ")
        + r#"
fun consumeTicket(own x: Ticket): Unit { println("other") }
fun observeTicket(x: Ticket): Unit { println("other") }
fun invokeTicket(action: () -> Unit): Unit { println("unused") }
"#;
    call_graph::with_source(&text, |unit| {
        let p = source::read(unit)?;
        let trace = p.replay_with(&[p.take.parameter, p.root])?;
        assert_eq!(
            p.verify(&trace)?,
            EXPECTED
                .replace("callback ", "reading ")
                .replace("drop ", "release ")
        );
        p.observe(unit)?;
        for (site, wrong) in [
            (p.take, "consumeTicket"),
            (p.read, "observeTicket"),
            (p.invoke, "invokeTicket"),
        ] {
            let mut changed = p.replay()?;
            let Some(event) = changed
                .events
                .iter_mut()
                .find(|e| e.action == replay::Action::Enter(site))
            else {
                return Err("missing selected declaration".into());
            };
            event.action = replay::Action::Enter(Call {
                target: unit.function(wrong)?.declaration().id(),
                ..site
            });
            assert!(p.verify(&changed).is_err(), "{wrong}");
        }
        Ok(())
    })
}

#[test]
fn actual_control_flow_selects_each_backedge_and_cleanup_site() -> Result<(), String> {
    let (first, second) = EXPECTED.split_once("reverse\n").unwrap();
    let swapped = SOURCE
        .replace("runTickets(1)", "runTickets(3)")
        .replace("runTickets(3)\n}", "runTickets(1)\n}");
    assert_eq!(check(&swapped)?, format!("{second}reverse\n{first}"));
    let jump_on_give = SOURCE
        .replace("runTickets(1)", "runTickets(2)")
        .replace("runTickets(3)", "runTickets(4)");
    let jumps = check(&jump_on_give)?;
    assert!(jumps.starts_with("callback 0\ntail\ndrop 0\ntransfer\ndrop 1\ncontinue\n"));
    assert!(jumps.ends_with("transfer\ndrop 3\ncontinue\n"));
    let negated = check(&SOURCE.replace("if (transfer)", "if (!transfer)"))?;
    assert_eq!(
        negated,
        check(&SOURCE.replace("transfer = false", "transfer = true"))?
    );
    assert!(negated.starts_with("transfer\ndrop 0\ncontinue\ncallback 1\ntail\ndrop 1\n"));
    let before = SOURCE.replace(
        "if (slot == jumpAt) { println(\"continue\"); continue }\n        println(\"tail\")",
        "println(\"tail\")\n        if (slot == jumpAt) { println(\"continue\"); continue }",
    );
    assert_eq!(
        check(&before)?,
        EXPECTED.replace("continue\n", "tail\ncontinue\n")
    );
    assert_eq!(check(&SOURCE.replace("slot < 4", "slot < 0"))?, "reverse\n");
    let short = check(&SOURCE.replace("slot < 4", "slot < 2"))?;
    assert_eq!(short.matches("drop ").count(), 4);
    assert_eq!(short.matches("continue").count(), 1);
    Ok(())
}

#[test]
fn unsupported_but_typed_bodies_are_not_replayed() -> Result<(), String> {
    for (from, to) in [
        ("Ticket(slot)", "Ticket(jumpAt)"),
        ("consumeTicket(item)", "consumeTicket(Ticket(slot))"),
        ("observeTicket(item)", "observeTicket(Ticket(slot))"),
        ("invokeTicket({", "invokeTicket(move {"),
        ("val used = action()", "println(\"ignored\")"),
        (
            "val used = action()",
            "val used = action(); val twice = action()",
        ),
        ("slot < 4", "slot < 5"),
        ("slot + 1", "slot + 0"),
        ("!transfer", "transfer"),
        ("slot == jumpAt", "slot == slot"),
        ("; continue", "; break"),
        ("callback ${item.generation}", "callback ${1}"),
        ("drop ${this.generation}", "drop ${0}"),
    ] {
        let text = SOURCE.replace(from, to);
        call_graph::with_source(&text, |unit| {
            assert!(
                source::read(unit).is_err(),
                "unsupported source admitted: {to}"
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn another_round_of_analysis_cannot_supply_the_trace_or_ownership() -> Result<(), String> {
    call_graph::with_source(SOURCE, |unit| {
        let p = source::read(unit)?;
        let trace = p.replay()?;
        call_graph::with_source(SOURCE, |other| {
            assert!(source::read(other)?.verify(&trace).is_err());
            assert!(p.observe(other).is_err());
            Ok(())
        })
    })
}

#[test]
fn every_action_belongs_to_the_current_instance_and_edge() -> Result<(), String> {
    use replay::Action::*;
    call_graph::with_source(SOURCE, |unit| {
        let p = source::read(unit)?;
        let reference = p.replay()?;
        assert_eq!(p.verify(&reference)?, EXPECTED);
        let reject = |edit: &dyn Fn(&mut Vec<replay::Event>)| {
            let mut trial = reference.clone();
            edit(&mut trial.events);
            assert!(p.verify(&trial).is_err(), "accepted {:?}", trial.events);
        };
        let mut visits = 0;
        // 逐项改根、挪轮、跨调用、漏记、重复或交换相邻动作。
        // 这也涵盖捕获先于回调归还、析构先于输出及越过回边的情况。
        for (i, event) in reference.events.iter().enumerate() {
            let other = if event.run == p.runs[0].0.site {
                p.runs[1].0
            } else {
                p.runs[0].0
            };
            reject(&|rows| rows[i].root = p.take.parameter);
            reject(&|rows| rows[i].occurrence = 1 + (event.occurrence + 1) % p.limit);
            reject(&|rows| rows[i].run = other.site);
            reject(&|rows| {
                rows.remove(i);
            });
            reject(&|rows| rows.insert(i, *event));
            if i + 1 < reference.events.len() {
                reject(&|rows| rows.swap(i, i + 1));
            }
            match event.action {
                Construct(_) => visits += 1,
                Drop(owner, span) if owner == p.take.parameter => {
                    reject(&|rows| rows[i].action = Drop(p.root, span))
                }
                Back(Some(_)) => reject(&|rows| rows[i].action = Back(None)),
                _ => {}
            }
        }
        assert_eq!(visits, 8);
        reject(&|rows| rows.retain(|e| e.run == p.runs[0].0.site));
        Ok(())
    })
}
