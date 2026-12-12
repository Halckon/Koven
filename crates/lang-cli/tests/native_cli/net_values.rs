//! SPEC-0927：`koven.net` 的地址值与错误类型（Guide v0.77 Guide 13「网络 owner 与 `koven.net`」）。
//! IPv6 文本按 RFC 5952：小写、去前导零、最长（并列取最先）且至少两组的零段压缩为 `::`。
use super::assert_both_native_entries;

#[test]
fn net_addresses_display_per_rfc_5952_on_both_entries() {
    assert_both_native_entries(
        r#"
import koven.net.IpAddr
import koven.net.SocketAddr

fun v6(s0: UShort, s1: UShort, s2: UShort, s3: UShort, s4: UShort, s5: UShort, s6: UShort, s7: UShort): IpAddr =
    IpAddr.V6(s0, s1, s2, s3, s4, s5, s6, s7)

fun main(): Unit {
    println("${IpAddr.V4(127u, 0u, 0u, 1u)}")
    println("${IpAddr.V4(255u, 255u, 255u, 255u)}")
    println("${v6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 0u)}")
    println("${v6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 1u)}")
    println("${v6(0x2001u, 0xdb8u, 0u, 0u, 1u, 0u, 0u, 1u)}")
    println("${v6(0x2001u, 0xdb8u, 0u, 1u, 1u, 1u, 1u, 1u)}")
    println("${v6(0xfe80u, 0u, 0u, 0u, 0u, 0u, 0u, 0u)}")
    println("${v6(0xffffu, 0xabcdu, 0x10u, 0u, 0x100u, 0u, 0u, 0u)}")
    println("${SocketAddr(IpAddr.V4(10u, 1u, 2u, 3u), 8080u)}")
    println("${SocketAddr(v6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 1u), 65535u)}")
    println("${SocketAddr(IpAddr.V4(0u, 0u, 0u, 0u), 0u) == SocketAddr(IpAddr.V4(0u, 0u, 0u, 0u), 0u)}")
    println("${IpAddr.V4(1u, 2u, 3u, 4u) == v6(0u, 0u, 0u, 0u, 0u, 0xffffu, 0x102u, 0x304u)}")
}
"#,
        b"127.0.0.1\n255.255.255.255\n::\n::1\n2001:db8::1:0:0:1\n2001:db8:0:1:1:1:1:1\nfe80::\nffff:abcd:10:0:100::\n10.1.2.3:8080\n[::1]:65535\ntrue\nfalse\n",
    );
}

/// `NetError` 是普通 class；`endpoint: SocketAddr?` 需要非泛型 class 中可空 value class 字段的布局。
#[test]
fn net_error_fields_and_display_on_both_entries() {
    assert_both_native_entries(
        r#"
import koven.net.*

fun describe(error: NetError): String {
    val at = error.endpoint
    val place = if (at == null) "none" else "${at}"
    val kind = when (error.kind) {
        NetErrorKind.AddressInUse -> "in-use"
        NetErrorKind.Other -> "other"
        else -> "?"
    }
    return kind + " " + place + " | " + "${error}"
}

fun main(): Unit {
    val bound = NetError(
        NetErrorKind.AddressInUse,
        "TcpListener.bind",
        SocketAddr(IpAddr.V6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 1u), 80u),
        "address already in use"
    )
    println(describe(bound))
    val closed = NetError(NetErrorKind.Other, "TcpListener.close", null, "io error")
    println(describe(closed))
    println(bound.operation + " " + bound.description)
}
"#,
        b"in-use [::1]:80 | TcpListener.bind [::1]:80: address already in use\nother none | TcpListener.close: io error\nTcpListener.bind address already in use\n",
    );
}

/// SPEC-0927：非泛型 class 中可空的非泛型 value class 字段按现有 tagged 布局降级，
/// 借用读取与显式 `this` 读取都留在 Refine。
#[test]
fn nullable_value_class_fields_in_classes_on_both_entries() {
    assert_both_native_entries(
        r#"
value class Point(val x: Int, val y: Int) : Display {
    override fun toString(): String = "(${this.x}, ${this.y})"
}
class Holder(val point: Point?, val count: Int) {
    fun total(): Int {
        val point = this.point
        if (point == null) { return this.count }
        return this.count + point.x + point.y
    }
}

fun show(holder: Holder): String {
    val point = holder.point
    if (point == null) { return "-" }
    return "${point}"
}

fun main(): Unit {
    val some = Holder(Point(1, 2), 10)
    val none = Holder(null, 20)
    println(show(some) + " " + show(none))
    println("${some.total()} ${none.total()}")
}
"#,
        b"(1, 2) -\n13 20\n",
    );
}
