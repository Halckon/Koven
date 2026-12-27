//! 同一份 transfer 经离线调用轨迹核对和原生执行。第二次调用只改变两个根的角色。
pub(super) fn source(exchange: bool) -> String {
    let (write, read) = if exchange {
        ("right", "left")
    } else {
        ("left", "right")
    };
    format!(
        r#"class Packet(val seq: Int)
fun inspect(inout target: Packet, borrow other: Packet) {{
    println("write=${{target.seq}} read=${{other.seq}}")
    target = Packet(target.seq * 10 + other.seq)
}}
fun consume(own packet: Packet) {{ println("consume=${{packet.seq}}") }}
fun transfer() {{
    var left = Packet(1)
    var right = Packet(2)
    inspect(&left, right)
    inspect(&{write}, {read})
    consume({write})
}}
fun main() {{ transfer() }}
"#
    )
}
