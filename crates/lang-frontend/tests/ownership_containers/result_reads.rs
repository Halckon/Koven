//! SPEC-1521：借用结果直接用在只读位置，来源借用保持到使用处完成。
use super::mutable_unit::check_each;

const HEAD: &str = "class C(val name: String, val n: Int)
class B(val name: String, val n: Int, val c: C)
fun name(b: B): borrow String from b = b.name
fun count(b: B): borrow Int from b = b.n
fun child(b: B): borrow C from b = b.c
fun poke(inout b: B): Int { b = B(\"z\", 2, C(\"y\", 3)); return 1 }
fun eat(own b: B): Int = 1
fun mk(): B = B(\"m\", 1, C(\"c\", 2))
fun give(own s: String) {}
";

fn check(body: &str, expected: &[&str], reads: usize) {
    let text = format!("{HEAD}fun run(own b: B, own s: String) {{ var v = b; {body} }}");
    check_each(&text, expected, |_, _, _, owned| {
        assert_eq!(owned.borrow_results().reads().len(), reads, "{body}");
    });
}

/// 每个结果只登记一处使用；使用处完成后，来源可以立刻改写或移走。
#[test]
fn a_result_is_read_in_place_and_the_source_is_free_afterwards() {
    for (read, reads) in [
        ("\"${name(v)}\"", 1),
        ("\"${(name(v))}${count(v)}\"", 2),
        ("name(v) == s", 1),
        ("s < name(v)", 1),
        ("count(v) == 1", 1),
        ("1 >= (count(v))", 1),
        ("name(v) != name(v)", 2),
        ("child(v).n", 1),
        ("child(v).n + 1", 1),
        ("child(v).name == s", 1),
        ("\"${child(v).name}${(child(v)).n}\"", 2),
    ] {
        check(&format!("val r = {read}; poke(&v); eat(v)"), &[], reads);
    }
}

/// 同一表达式中，结果求值之后不能改写或移走来源；反过来先改写再读取是合法的。
#[test]
fn the_source_stays_borrowed_until_the_whole_use_completes() {
    for read in [
        "\"${name(v)}${poke(&v)}\"",
        "\"${count(v)}${poke(&v)}\"",
        "\"${child(v).n}${eat(v)}\"",
        "count(v) == poke(&v)",
        "child(v).n < eat(v)",
    ] {
        check(&format!("val r = {read}"), &["L0135"], 0);
    }
    check("val r = \"${poke(&v)}${count(v)}\"", &[], 1);
    check("val r = poke(&v) == count(v)", &[], 1);
    // 单独读出的可复制字段在读取处就已交付，不再占用来源。
    check("val r = child(v).n + poke(&v)", &[], 1);
}

/// 结果仍不能成为 owned 值；其余运算与没有稳定来源的结果按原规则拒绝。
#[test]
fn owned_uses_other_operators_and_temporary_sources_stay_rejected() {
    for (body, code) in [
        ("val r = name(v)", "L0163"),
        ("give(name(v))", "L0163"),
        ("val r = count(v) + 1", "L0164"),
        ("val r = name(v) + s", "L0164"),
        ("val r = s + name(v)", "L0164"),
        ("val r = \"${name(mk())}\"", "L0164"),
        ("val r = count(mk()) == 1", "L0164"),
        ("val r = child(mk()).n", "L0164"),
    ] {
        check(body, &[code], 0);
    }
}
