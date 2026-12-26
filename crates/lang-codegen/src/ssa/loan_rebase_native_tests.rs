//! SPEC-1381 归根再借用的可执行验证。手工 SSA 经真实发射、链接后运行；`free` 填充垃圾值且不归还内存，
//! 悬空读取会改变求和结果，析构次数由分配计数核对。
use super::{loan_rebase_test_support::*, model::*, native_bounded::execute_binary};
use std::{fs, process::Command};

/// `fun sum(list): Int { borrow var cur = list.head; while (cur != null) { total += cur.value; cur = cur.next } }`。
/// `alias` 时改为先换绑，再经旧值的别名读取。
fn sum(fixture: &mut Fixture, name: &str, alias: bool) -> FunctionId {
    let t = fixture.types;
    fixture.function(name, vec![t.int], vec![shared(t.list)], |b, entry, p| {
        let total = EntityType::Value(t.int);
        let (header, h) = b.block(vec![shared(t.node_opt), total]);
        let (inside, i) = b.block(vec![shared(t.node_opt), total, shared(t.node)]);
        let (done, d) = b.block(vec![shared(t.node_opt), total]);
        let first = b.field(entry, p[0], HEAD);
        let zero = b.int(entry, 0);
        b.goto(entry, (header, &[first, zero]));
        b.presence(header, h[0], (done, &h), (inside, &h));
        let (next, total) = if alias {
            let next = b.field(inside, i[2], NEXT);
            let advanced = b.rebase(inside, p[0], next);
            let number = b.read(inside, i[2], VALUE);
            for loan in [next, i[2], i[0]] {
                b.end(inside, loan);
            }
            (advanced, b.add(inside, i[1], number))
        } else {
            let number = b.read(inside, i[2], VALUE);
            let total = b.add(inside, i[1], number);
            (b.advance(inside, p[0], i[0], i[2]), total)
        };
        b.goto(inside, (header, &[next, total]));
        b.end(done, d[0]);
        b.ret(done, &[d[1]]);
    })
}

/// 跳过 2（`continue`），遇 99 `break`，遇 77 提前返回 `total + 5000`。
fn controls(fixture: &mut Fixture) -> FunctionId {
    let t = fixture.types;
    fixture.function(
        "controls",
        vec![t.int],
        vec![shared(t.list)],
        |b, entry, p| {
            let total = EntityType::Value(t.int);
            let carried = vec![shared(t.node_opt), total];
            let opened = vec![shared(t.node_opt), total, shared(t.node)];
            let (header, h) = b.block(carried.clone());
            let (done, d) = b.block(carried);
            let mut arm = || b.block(opened.clone());
            let (inside, i) = arm();
            let (skip, s) = arm();
            let (not_skip, ns) = arm();
            let (stop, st) = arm();
            let (not_stop, nt) = arm();
            let (leave, l) = arm();
            let (step, e) = arm();
            let first = b.field(entry, p[0], HEAD);
            let zero = b.int(entry, 0);
            b.goto(entry, (header, &[first, zero]));
            b.presence(header, h[0], (done, &h), (inside, &h));
            let number = b.read(inside, i[2], VALUE);
            let is_skip = b.equals(inside, number, 2);
            b.split(inside, is_skip, (skip, &i), (not_skip, &i));
            // continue：换绑后直接回到循环头。
            let next = b.advance(skip, p[0], s[0], s[2]);
            b.goto(skip, (header, &[next, s[1]]));
            let is_stop = b.equals(not_skip, number, 99);
            b.split(not_skip, is_stop, (stop, &ns), (not_stop, &ns));
            // break：只结束本轮视图，游标在循环之后结束。
            b.end(stop, st[2]);
            b.goto(stop, (done, &[st[0], st[1]]));
            let is_leave = b.equals(not_stop, number, 77);
            b.split(not_stop, is_leave, (leave, &nt), (step, &nt));
            // return：在自己的退出边上结束视图与游标。
            b.end(leave, l[2]);
            b.end(leave, l[0]);
            let marker = b.int(leave, 5000);
            let early = b.add(leave, l[1], marker);
            b.ret(leave, &[early]);
            let total = b.add(step, e[1], number);
            let next = b.advance(step, p[0], e[0], e[2]);
            b.goto(step, (header, &[next, total]));
            b.end(done, d[0]);
            b.ret(done, &[d[1]]);
        },
    )
}

/// owner 与游标同在一个函数：owner、根 loan、游标都经块参数过边；循环后根解冻，改写再读取 `count`。
fn local_owner(fixture: &mut Fixture, name: &str, values: &[i128]) -> FunctionId {
    let t = fixture.types;
    fixture.function(name, vec![t.int], vec![], |b, entry, _| {
        let carried = vec![
            EntityType::Value(t.list),
            shared(t.list),
            shared(t.node_opt),
            EntityType::Value(t.int),
        ];
        let (header, h) = b.block(carried.clone());
        let mut opened = carried.clone();
        opened.push(shared(t.node));
        let (inside, i) = b.block(opened);
        let (done, d) = b.block(carried);
        let owner = b.list(entry, values);
        let root = b.borrow(entry, owner, LoanKind::Shared);
        let first = b.field(entry, root, HEAD);
        let zero = b.int(entry, 0);
        b.goto(entry, (header, &[owner, root, first, zero]));
        b.presence(header, h[2], (done, &h), (inside, &h));
        let number = b.read(inside, i[4], VALUE);
        let total = b.add(inside, i[3], number);
        let next = b.advance(inside, i[1], i[2], i[4]);
        b.goto(inside, (header, &[i[0], i[1], next, total]));
        b.end(done, d[2]);
        b.end(done, d[1]);
        let access = b.borrow(done, d[0], LoanKind::Exclusive);
        b.effect(
            done,
            Operation::HeapFieldReplace {
                receiver: loan(access),
                field: COUNT,
                value: value(d[3]),
            },
        );
        b.end(done, access);
        let view = b.borrow(done, d[0], LoanKind::Shared);
        let count = b.read(done, view, COUNT);
        b.end(done, view);
        b.effect(done, Operation::Drop { owner: value(d[0]) });
        b.ret(done, &[count]);
    })
}

/// 调用被测函数并核对结果，不等则 abort。
fn expect(
    fixture: &mut Fixture,
    name: &str,
    callee: FunctionId,
    list: Option<&[i128]>,
    expected: i128,
) -> FunctionId {
    let t = fixture.types;
    fixture.function(name, vec![], vec![], |b, entry, _| {
        let (good, _) = b.block(vec![]);
        let (bad, _) = b.block(vec![]);
        let owned = list.map(|values| {
            let owner = b.list(entry, values);
            (owner, b.borrow(entry, owner, LoanKind::Shared))
        });
        let result = b.op(
            entry,
            Operation::DirectCall {
                callee,
                receiver: None,
                arguments: owned.iter().map(|(_, root)| *root).collect(),
            },
            EntityType::Value(t.int),
        );
        if let Some((owner, root)) = owned {
            b.end(entry, root);
            b.effect(
                entry,
                Operation::Drop {
                    owner: value(owner),
                },
            );
        }
        let same = b.equals(entry, result, expected);
        b.split(entry, same, (good, &[]), (bad, &[]));
        b.ret(good, &[]);
        b.abort(bad);
    })
}

const COUNTER: &str = r#"
#include <assert.h>
#include <stdlib.h>
#include <string.h>
static long allocations, frees;
void *counted_malloc(size_t size) {
    size_t *block = malloc(size + 16);
    assert(block);
    block[0] = size;
    block[1] = 1;
    ++allocations;
    return (char *)block + 16;
}
void counted_free(void *pointer) {
    if (!pointer) return;
    size_t *block = (size_t *)((char *)pointer - 16);
    assert(block[1] == 1);
    block[1] = 0;
    memset(pointer, 0x5a, block[0]);
    ++frees;
}
__attribute__((destructor)) static void verify(void) {
    assert(allocations > 0 && allocations == frees);
}
"#;

#[test]
fn rebased_cursors_walk_owned_chains_natively() {
    let mut fixture = Fixture::new();
    let plain = sum(&mut fixture, "sum", false);
    let alias = sum(&mut fixture, "alias", true);
    let controls = controls(&mut fixture);
    let mut cases = Vec::new();
    let rows: [(FunctionId, &[i128], i128); 13] = [
        (plain, &[], 0),
        (plain, &[5], 5),
        (plain, &[1, 20, 300], 321),
        (alias, &[], 0),
        (alias, &[1, 20, 300], 321),
        (controls, &[], 0),
        (controls, &[1, 2, 3], 4),
        (controls, &[2, 2], 0),
        (controls, &[99, 1], 0),
        (controls, &[1, 99, 5], 1),
        (controls, &[77], 5000),
        (controls, &[1, 2, 77, 5], 5001),
        (controls, &[4, 5, 6], 15),
    ];
    for (index, (callee, values, expected)) in rows.into_iter().enumerate() {
        let name = format!("case{index}");
        cases.push(expect(&mut fixture, &name, callee, Some(values), expected));
    }
    let locals: [(&[i128], i128); 3] = [(&[], 0), (&[9], 9), (&[1, 20, 300], 321)];
    for (index, (values, expected)) in locals.into_iter().enumerate() {
        let callee = local_owner(&mut fixture, &format!("local{index}"), values);
        let name = format!("local_case{index}");
        cases.push(expect(&mut fixture, &name, callee, None, expected));
    }
    let app = fixture.function("app", vec![], vec![], |b, entry, _| {
        for callee in cases {
            b.effect(
                entry,
                Operation::DirectCall {
                    callee,
                    receiver: None,
                    arguments: Vec::new(),
                },
            );
        }
        b.effect(
            entry,
            Operation::PrintLiteral {
                bytes: b"cursor\n".to_vec(),
            },
        );
        b.ret(entry, &[]);
    });
    let ir = crate::llvm::render_verified_program_with_entry(&fixture.program, app).unwrap();
    // 归根是指针恒等：游标只经 PHI 传递，被测函数没有栈槽。
    let start = ir.find("@f0.sum(").expect("sum definition");
    let body = &ir[start..start + ir[start..].find("\n}").unwrap()];
    assert!(
        body.contains("phi ptr") && !body.contains("alloca"),
        "{body}"
    );
    execute_counted(&ir, b"cursor\n");
}

/// 以计数且填充垃圾值的分配器在两种优化级别运行；悬空读取、重复释放和泄漏都会失败。
fn execute_counted(ir: &str, expected: &[u8]) {
    let ir = ir
        .replace("@malloc(", "@counted_malloc(")
        .replace("@free(", "@counted_free(");
    assert!(ir.contains("@counted_malloc(") && ir.contains("@counted_free("));

    let directory = crate::native_tests::TestDirectory::create();
    let (llvm, object) = (directory.join("cursor.ll"), directory.join("cursor.o"));
    let (counter, executable) = (directory.join("counter.c"), directory.join("cursor"));
    fs::write(&llvm, ir).unwrap();
    fs::write(&counter, COUNTER).unwrap();
    for optimization in ["-O0", "-O2"] {
        let compiled = Command::new(crate::test_support::ir_clang())
            .args([optimization, "-c"])
            .arg(&llvm)
            .arg("-o")
            .arg(&object)
            .output()
            .unwrap();
        assert!(compiled.status.success(), "{compiled:?}");
        let linked = Command::new(crate::test_support::clang())
            .arg(&object)
            .arg(&counter)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(linked.status.success(), "{linked:?}");
        execute_binary(&executable, expected);
    }
}

/// 源码经前端与细化层 lowering：遍历、提前返回、旧别名、遍历后改根，以及三种根的建立方式。
#[test]
fn source_cursors_walk_and_release_chains_natively() {
    let source = r#"
class Node(val value: Int, var next: Node?) { deinit() { println("drop ${value}") } }
class Chain(var head: Node?, var other: Node?) {
    inout fun trim(): Int {
        var n = 0
        borrow var cur = this.head
        while (cur != null) { n = n + cur.value; cur = cur.next }
        cur = other
        if (cur != null) { n = n + cur.value * 10 }
        head = null
        return n
    }
}

fun find(list: Chain, wanted: Int): Int {
    var steps = 0
    borrow var cur: Node? = list.head
    while (true) {
        if (cur == null) { break }
        borrow val node = cur
        cur = node.next
        if (node.value == wanted) { return steps }
        steps = steps + 1
    }
    return -1
}

fun local(): Int {
    val list = Chain(Node(4, Node(5, null)), null)
    borrow var cur = list.head
    borrow val old = cur
    cur = list.other
    if (cur == null) { cur = list.head }
    var total = 0
    while (cur != null) { total = total + cur.value; cur = cur.next }
    if (old != null) { total = total * 10 + old.value }
    return total
}

fun entry(): Unit {
    var list = Chain(Node(1, Node(2, Node(3, null))), Node(7, null))
    println("${find(list, 3)} ${find(list, 9)}")
    println("${local()}")
    println("${list.trim()} ${find(list, 1)}")
}
"#;
    let ir = crate::native_tests::boxed_enum_tests::lower_to_llvm("borrow-cursor.ko", source);
    execute_counted(
        &ir,
        b"2 -1\ndrop 4\ndrop 5\n94\ndrop 1\ndrop 2\ndrop 3\n76 -1\ndrop 7\n",
    );
}
