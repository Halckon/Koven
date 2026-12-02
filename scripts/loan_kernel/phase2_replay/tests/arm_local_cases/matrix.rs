use super::{ARM, Borrow, Value, at, replay};
use koven_offline_kernel::input::Span;

const BINDING: &str = "borrow val view = nameOf(source, other)";
const READ: &str = "println(view)";
const OWNERS: [&str; 2] = ["source", "other"];
const WORDS: [&str; 13] = [
    "", "r", "s", "o", "rr", "rs", "ro", "sr", "ss", "so", "or", "os", "oo",
];

/// r/s/o 依次表示读取 view、消费 source、消费 other。写入语句时记录消费实参区间。
fn append(source: &mut String, indent: &str, word: &str) -> Vec<(usize, Span)> {
    let mut moves = Vec::new();
    for op in word.bytes() {
        source.push_str(indent);
        if op == b'r' {
            source.push_str(READ);
        } else {
            let local = match op {
                b's' => 0,
                b'o' => 1,
                _ => unreachable!(),
            };
            source.push_str("consume(");
            moves.push((local, at(source.len(), OWNERS[local])));
            source.push_str(OWNERS[local]);
            source.push(')');
        }
        source.push('\n');
    }
    moves
}

fn expected_borrow(source: &str, moves: &[(usize, Span)], parameter: Span) -> Borrow {
    let end = [BINDING, READ]
        .into_iter()
        .filter_map(|stmt| source.rfind(stmt).map(|start| start + stmt.len()))
        .max()
        .unwrap();
    let mut moved = [None; 2];
    for &(local, primary) in moves {
        let (code, origin) = if local == 0 && primary.start < end {
            let start = source.find("nameOf(source, other)").unwrap() + "nameOf(".len();
            ("L0135", at(start, "source"))
        } else if let Some(first) = moved[local].replace(primary) {
            ("L0131", first)
        } else {
            continue;
        };
        return Borrow::Rejected {
            code,
            local,
            primary,
            origin,
            parameter,
        };
    }
    Borrow::Accepted {
        source: 0,
        field: 0,
        end,
    }
}

fn expected_owner(local: usize, moves: &[(usize, Span)], parameter: Span) -> Value {
    let mut uses = moves.iter().filter(|(owner, _)| *owner == local);
    match (uses.next(), uses.next()) {
        (Some(&(_, origin)), Some(&(_, primary))) => Value::Rejected {
            code: "L0131",
            primary,
            origin,
            parameter,
        },
        (Some(_), None) => Value::Transferred,
        _ => Value::Retained,
    }
}

#[test]
fn every_arm_local_path_keeps_the_borrow_and_each_unborrowed_owner_witness() {
    let (prefix, rest) = ARM.split_once("    if (flag) {\n").unwrap();
    let (_, main) = rest.split_once("    }\n}\nfun main").unwrap();
    let formal = "own h: Holder";
    let parameter = at(prefix.find(formal).unwrap(), formal);
    for (bound, has_else) in [(0, true), (1, true), (0, false)] {
        let other_words: &[&str] = if has_else { &["", "s", "o"] } else { &[""] };
        for word in WORDS {
            for &other in other_words {
                for join in ["", "s", "o"] {
                    let mut source = format!("{prefix}    if (flag) {{\n");
                    let mut paths = [Vec::new(), Vec::new()];
                    for (arm, moves) in paths.iter_mut().enumerate() {
                        if arm == 1 && has_else {
                            source.push_str("    } else {\n");
                        }
                        let ops = if arm == bound {
                            source.push_str(&format!("        {BINDING}\n"));
                            word
                        } else {
                            other
                        };
                        *moves = append(&mut source, "        ", ops);
                    }
                    source.push_str("    }\n");
                    let common = append(&mut source, "    ", join);
                    source.push_str("}\nfun main");
                    source.push_str(main);
                    for path in &mut paths {
                        path.extend_from_slice(&common);
                    }
                    let owners = [0, 1].map(|i| expected_owner(i, &paths[1 - bound], parameter));
                    assert_eq!(
                        replay(&source).map(|r| (r.borrowed_in_then, r.borrowed, r.unborrowed)),
                        Ok((
                            bound == 0,
                            expected_borrow(&source, &paths[bound], parameter),
                            Vec::from(owners),
                        )),
                        "bound={bound} else={has_else} word={word:?} other={other:?} join={join:?}"
                    );
                }
            }
        }
    }
}
