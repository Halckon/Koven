//! 同一份 transfer 经离线调用轨迹核对和原生执行。第二次可交换根和倒序书写具名实参。

#[derive(Clone, Copy)]
pub(super) enum SecondCall {
    Positional,
    ReversedNamed,
}

pub(super) fn source(exchange: bool, style: SecondCall) -> String {
    let (write, read) = if exchange {
        ("right", "left")
    } else {
        ("left", "right")
    };
    source_with_roots(write, read, style)
}

pub(super) fn source_with_roots(write: &str, read: &str, style: SecondCall) -> String {
    let arguments = match style {
        SecondCall::Positional => format!("&{write}, {read}"),
        SecondCall::ReversedNamed => format!("other = {read}, target = &{write}"),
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
    inspect({arguments})
    consume({write})
}}
fun main() {{ transfer() }}
"#
    )
}
