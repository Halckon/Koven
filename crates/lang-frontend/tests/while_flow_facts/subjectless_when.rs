use super::{Case, Mark, NodeKind, Shape, assert_cases, read};

#[test]
fn subjectless_when_narrows_matched_arm_else_later_arms_and_fallthrough() {
    let payload = || Mark {
        name: "payload",
        text: "x.value",
        kind: NodeKind::Other,
        shape: Shape::Int,
    };
    assert_cases(&[
        Case {
            name: "not-null-narrows-matched-arm",
            text: "fun probe(x: Int?): Int = when { x != null -> /*body*/x; else -> 0 }",
            marks: vec![read("body", Shape::Int)],
            rejected: None,
        },
        Case {
            name: "null-check-narrows-else-and-later-arms",
            text: "fun probe(x: Int?, flag: Boolean): Int = when {
                x == null -> 0
                flag -> /*arm2*/x
                else -> /*else*/x
            }",
            marks: vec![read("arm2", Shape::Int), read("else", Shape::Int)],
            rejected: None,
        },
        Case {
            name: "early-return-null-check-narrows-fallthrough",
            text: "fun probe(x: Int?): Int {
                when { x == null -> return 0 }
                return /*after*/x
            }",
            marks: vec![read("after", Shape::Int)],
            rejected: None,
        },
        Case {
            name: "and-condition-narrows-matched-arm",
            text: "fun probe(x: Int?, flag: Boolean): Int = when {
                x != null && flag -> /*body*/x
                else -> 0
            }",
            marks: vec![read("body", Shape::Int)],
            rejected: None,
        },
        Case {
            name: "comma-alternatives-intersect-narrowing",
            text: "fun probe(x: Int?, flag: Boolean): Int = when {
                x != null, flag -> /*reject*/x
                else -> 0
            }",
            marks: vec![read("reject", Shape::Error)],
            rejected: Some("reject"),
        },
        Case {
            name: "comma-alternatives-both-proving-keep-narrowing",
            text: "fun probe(x: Int?, flag: Boolean): Int = when {
                x != null && flag, x != null -> /*body*/x
                else -> 0
            }",
            marks: vec![read("body", Shape::Int)],
            rejected: None,
        },
        Case {
            name: "condition-inout-after-test-kills-narrowing",
            text: "fun clear(inout value: Int?): Boolean { value = null; return true }
            fun probe(input: Int?): Int {
                var x = input
                return when {
                    x != null && clear(&x) -> /*reject*/x
                    else -> 0
                }
            }",
            marks: vec![read("reject", Shape::Error)],
            rejected: Some("reject"),
        },
        Case {
            name: "enum-is-test-narrows-matched-arm",
            text: "enum class Shape { A(value: Int), B }
            fun probe(x: Shape): Int = when {
                x is Shape.A -> /*payload*/x.value
                else -> 0
            }",
            marks: vec![payload()],
            rejected: None,
        },
    ]);
}
