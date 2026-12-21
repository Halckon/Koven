//! 布尔变量依次控制本轮与下一轮。原件只在退出时清理，变体每轮再交付指定的根。
pub(crate) const LOOP: &str = r#"
class Resource(val name: String) { deinit() { println(this.name) } }
fun atJoin(first: Boolean, second: Boolean): Unit {
    val outer = Resource("outer")
    var current = first
    var next = second
    while (current) {
        current = next
        next = false
        val a = Resource("a")
        val b = Resource("b")
    }
}
"#;

pub(crate) fn handoff(argument: &str) -> String {
    LOOP.replace(
        "var current",
        "val retained = Resource(\"retained\")\n    var current",
    )
    .replace(
        "val b = Resource(\"b\")",
        &format!(
            "val b = Resource(\"b\")\n        consume({argument})\n        val c = Resource(\"c\")"
        ),
    ) + "\nfun consume(own item: Resource): Unit { println(\"consume\") }\n"
}
