//! E3 L11：没有自身 deinit 的泛型 class 以资源类型实参实例化（`Holder<R>`），
//! 堆 owner 经具体字段析构。每例经单文件与项目两个入口构建运行，逐字节断言析构顺序。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

/// SPEC-0963 非目标里的原样输入：`Holder<R>(R(1))` 在 `main` 中直接构造。
#[test]
fn generic_holder_of_resource_drops_field_once() {
    assert_both_native_entries(
        r#"class R(val id: Int) { deinit() { println("drop ${id}") } }
class Holder<T>(val v: T)
fun main() { val h = Holder<R>(R(1)); println("${h.v.id}") }
"#,
        b"1\ndrop 1\n",
    );
}

/// 推断实参、泛型函数返回、多类型参数与纯内存实参并存；作用域结束逆声明序析构。
#[test]
fn generic_classes_with_resource_arguments_drop_in_reverse_declaration_order() {
    assert_both_native_entries(
        r#"class R(val id: Int) { deinit() { println("drop ${id}") } }
class Pair2<A, B>(val a: A, val b: B)
class Holder<T>(val v: T)
fun <T> wrap(own v: T): Holder<T> = Holder(v)
fun main() {
    val first = Holder(R(1))
    val second = wrap(R(2))
    val p = Pair2(R(3), 4)
    println("built ${first.v.id} ${second.v.id} ${p.a.id} ${p.b}")
    val plain = Holder(5)
    println("plain ${plain.v}")
}
"#,
        b"built 1 2 3 4\nplain 5\ndrop 3\ndrop 2\ndrop 1\n",
    );
}

/// 嵌套、集合元素、`var` 重新赋值与提前返回：每个资源恰好析构一次。
#[test]
fn generic_resource_holders_follow_reassignment_collections_and_early_return() {
    assert_both_native_entries(
        r#"class R(val id: Int) { deinit() { println("drop ${id}") } }
class Holder<T>(val v: T)
fun <T> peek(h: Holder<T>): Int = 7
fun pick(flag: Boolean): Int {
    val a = Holder(R(10))
    if (flag) { return 1 }
    val b = Holder(R(11))
    println("both ${a.v.id} ${b.v.id}")
    return 2
}
fun main() {
    val nested = Holder(Holder(R(1)))
    println("nested ${nested.v.v.id} ${peek(nested)}")
    val items = listOf(Holder(R(2)), Holder(R(3)))
    println("items ${items.size}")
    var slot = Holder(R(4))
    slot = Holder(R(5))
    println("slot ${slot.v.id}")
    println("pick ${pick(true)}")
    println("pick ${pick(false)}")
    println("end")
}
"#,
        b"nested 1 7\nitems 2\ndrop 4\nslot 5\ndrop 10\npick 1\nboth 10 11\ndrop 11\ndrop 10\npick 2\nend\ndrop 5\ndrop 3\ndrop 2\ndrop 1\n",
    );
}

/// 拒绝对照：带自身 deinit 的泛型 class 需要按实例特化的 deinit，仍结构化拒绝。
#[test]
fn generic_class_with_own_deinit_stays_rejected() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(
        &source,
        r#"class R(val id: Int) { deinit() { println("drop ${id}") } }
class Owned<T>(val v: T) { deinit() { println("owned") } }
fun main() { val o = Owned(R(1)); println("${o.v.id}") }
"#,
    )
    .expect("source write");
    let output = directory.join("out");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        output.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(2), "{built:?}");
    let stderr = String::from_utf8_lossy(&built.stderr);
    assert!(stderr.contains("UnsupportedNode"), "{built:?}");
    assert!(!stderr.contains("InvalidModel"), "{built:?}");
}
