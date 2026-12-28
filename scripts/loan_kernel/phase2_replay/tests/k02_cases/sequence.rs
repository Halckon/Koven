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

// SPEC-1452：手写预期只引用构造标签。转移不会创建新的资源实例。
pub(super) fn relocations() -> impl Iterator<Item = Case> {
    [
        ("overwrite", "a = b\n    take(a)", vec![1, 2]),
        ("refill", "take(a)\n    a = b", vec![1, 2]),
        ("selfMove", "a = a\n    b = b", vec![2, 1]),
        ("bind", "val tmp = a", vec![1, 2]),
        ("swap", "val tmp = a\n    a = b\n    b = tmp", vec![1, 2]),
        ("roundTrip", "b = a\n    a = b\n    a = a", vec![2, 1]),
        ("rebuild", "b = a\n    a = Handle(\"4\")\n    b = a", vec![2, 1, 4]),
    ]
    .into_iter()
    .map(|(name, steps, drops)| Case {
        name: name.into(),
        function: format!(
            "fun {name}(): Unit {{\n    var a = Handle(\"1\")\n    var b = Handle(\"2\")\n    {steps}\n}}\n"
        ),
        drops: Some(drops),
    })
}
