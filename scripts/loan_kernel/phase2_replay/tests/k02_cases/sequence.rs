//! Three steps over two writable resources. Both consumers use these exact function bodies.
pub(super) const PRELUDE: &str = r#"class Handle(val id: String) { deinit() { println(this.id) } }
fun take(own h: Handle): Unit {}
"#;

pub(super) struct Case {
    pub name: String,
    pub function: String,
    pub drops: Option<Vec<u8>>,
}

pub(super) fn cases() -> impl Iterator<Item = Case> {
    (0..64).map(|index: usize| {
        let name = format!("trial{index}");
        let mut function = format!(
            "fun {name}(): Unit {{\n    var a = Handle(\"1\")\n    var b = Handle(\"2\")\n"
        );
        // Number each construction independently of compiler slots and spans.
        let mut live = [Some(1), Some(2)];
        let mut drops = vec![];
        let mut valid = true;
        for step in 0..3 {
            let op = (index >> (2 * step)) & 3;
            let slot = op % 2;
            let root = ["a", "b"][slot];
            let old = live[slot].take();
            if op < 2 {
                function.push_str(&format!("    take({root})\n"));
                valid &= old.is_some();
            } else {
                let id = 3 + step;
                function.push_str(&format!("    {root} = Handle(\"{id}\")\n"));
                live[slot] = Some(id);
            }
            // Both a consume by take and an overwrite release the previous value.
            drops.extend(old);
        }
        function.push_str("}\n");
        drops.extend(live.into_iter().rev().flatten());
        Case {
            name,
            function,
            drops: valid.then_some(drops),
        }
    })
}
