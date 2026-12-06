use crate::{host, project, site, whole_call_input::project_with_prints};
use koven_offline_kernel::cleanup::trace::{self, Disposition::*};

const SOURCE: &str = r#"class Left(val id: Int) { deinit() { println("left") } }
class Right(val id: Int) { deinit() { println("right") } }
fun inspect(borrow id: Int, own item: Right): Unit {}
fun transfer(): Left {
    val a = Left(1)
    val b = Right(2)
    inspect(a.id, b)
    return a
}
fun main(): Unit { val result = transfer(); println("returned") }
"#;

#[test]
fn the_local_drop_stays_between_argument_delivery_and_result_cleanup() {
    let own = (Own { argument: 1 }, 1, 1);
    let moved = (Move, 0, 0);
    for (text, expected, output) in [
        (
            SOURCE.to_owned(),
            vec![own, moved],
            vec!["right", "returned", "left"],
        ),
        (
            SOURCE
                .replace("val a =", "var a =")
                .replace("return a", "a = Left(3)\n    return a"),
            vec![own, (Overwrite, 0, 0), (Move, 0, 3)],
            vec!["right", "left", "returned", "left"],
        ),
        (
            SOURCE
                .replace("val b =", "var b =")
                .replace("return a", "b = Right(3)\n    return a"),
            vec![own, moved, (Return, 1, 3)],
            vec!["right", "right", "returned", "left"],
        ),
    ] {
        let projection = project_with_prints(&text, "transfer").unwrap();
        assert_eq!(
            projection.prints,
            [Some(site(45, 51)), Some(site(103, 110))]
        );
        assert!(project(&text, "transfer").is_err());
        let events = trace::replay(&projection.input, &[0]).unwrap();
        assert_eq!(
            events
                .iter()
                .map(|e| (e.disposition, e.owner, e.instance.site.init_index))
                .collect::<Vec<_>>(),
            expected
        );

        // 在此固定程序中，实参的打印位于标记前，返回值的打印位于标记后。
        // 只比较这三个无转义字面量，不在宿主实现字符串求值。
        let mut predicted = Vec::new();
        let mut returned = None;
        for event in events {
            let span = projection.prints[event.owner].unwrap();
            let label = text[span.start..span.end]
                .strip_prefix('"')
                .unwrap()
                .strip_suffix('"')
                .unwrap();
            match event.disposition {
                Move => returned = Some(label),
                Own { argument: 1 } | Overwrite | Return => predicted.push(label),
                _ => panic!("unexpected event in the fixed caller"),
            }
        }
        predicted.extend(["returned", returned.unwrap()]);
        assert_eq!(predicted, output);
    }
}

#[test]
fn only_a_selected_standard_literal_print_is_recorded() {
    let silent = SOURCE
        .replace("println(\"left\")", "")
        .replace("\"right\"", "\"右\\n侧\"");
    let projection = project_with_prints(&silent, "transfer").unwrap();
    assert_eq!(projection.prints[0], None);
    let span = projection.prints[1].unwrap();
    assert_eq!(span, site(88, 98));
    assert_eq!(&silent[span.start..span.end], "\"右\\n侧\"");
    for text in [
        format!("fun println(borrow text: String): Unit {{}}\n{SOURCE}"),
        SOURCE.replace("\"left\"", "\"value=${true}\""),
        SOURCE.replace(
            "println(\"left\")",
            "println(\"left\")\n println(\"again\")",
        ),
        SOURCE
            .replace("borrow id: Int", "borrow id: Left")
            .replace("inspect(a.id,", "inspect(a,"),
    ] {
        host::with_source(&text, |_, _, _| Ok(())).unwrap();
        assert!(project_with_prints(&text, "transfer").is_err(), "{text}");
    }
}

#[test]
fn a_saved_root_keeps_the_print_of_the_instance_it_received() {
    // 调用前保存的根是第三个槽，必须沿用来源实例的打印，而不是按槽号错配。
    let text = SOURCE
        .replace(
            "inspect(a.id, b)",
            "val saved = a\n    inspect(saved.id, b)",
        )
        .replace("return a", "return saved");
    let projection = project_with_prints(&text, "transfer").unwrap();
    assert_eq!(projection.prints.len(), 3);
    assert_eq!(projection.prints[2], projection.prints[0]);
    assert!(project(&text, "transfer").is_err());
    let events = trace::replay(&projection.input, &[0]).unwrap();
    let labels: Vec<_> = events
        .iter()
        .map(|e| {
            let span = projection.prints[e.owner].unwrap();
            (e.disposition, &text[span.start + 1..span.end - 1])
        })
        .collect();
    assert_eq!(labels, [(Own { argument: 1 }, "right"), (Move, "left")]);
}
