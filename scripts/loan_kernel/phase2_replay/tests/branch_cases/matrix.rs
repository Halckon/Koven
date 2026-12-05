use super::{OTHER_ARM, Outcome, Span, conflict, live_to_exit, replay};

#[derive(Clone, Copy, Debug)]
enum Action {
    Empty,
    Read,
    MoveSource,
    MoveOther,
}

const ACTIONS: [Action; 4] = [
    Action::Empty,
    Action::Read,
    Action::MoveSource,
    Action::MoveOther,
];

#[derive(Clone, Copy)]
enum Moved {
    Source(usize),
    Other(Span),
}

/// 写出源码时记下消费实参的位置，以便独立核对宿主从 Phase 2 提取的字节区间。
fn append(source: &mut String, indent: &str, action: Action) -> Option<Moved> {
    let start = source.len() + indent.len() + "consume(".len();
    let (statement, moved) = match action {
        Action::Empty => return None,
        Action::Read => ("println(view)\n", None),
        Action::MoveSource => ("consume(source)\n", Some(Moved::Source(start))),
        Action::MoveOther => (
            "consume(other)\n",
            Some(Moved::Other(Span {
                start,
                end: start + "other".len(),
            })),
        ),
    };
    source.push_str(indent);
    source.push_str(statement);
    moved
}

fn expected(source: &str, moves: [Option<Moved>; 3]) -> Outcome {
    let mut first_other = None;
    for moved in moves.into_iter().flatten() {
        match moved {
            Moved::Source(start) => return conflict(start),
            Moved::Other(primary) => {
                if let Some(origin) = first_other.replace(primary) {
                    return Outcome::Rejected {
                        code: "L0131",
                        local: 1,
                        primary,
                        origin,
                        parameter: Span { start: 43, end: 56 },
                    };
                }
            }
        }
    }
    live_to_exit(source)
}

#[test]
fn every_outer_binding_path_reports_its_own_first_error_or_scope_exit() {
    let (prefix, rest) = OTHER_ARM.split_once("    if (flag)").unwrap();
    let (_, main) = rest.split_once("}\nfun main").unwrap();
    for before in ACTIONS {
        for left in ACTIONS {
            for right in ACTIONS.map(Some).into_iter().chain([None]) {
                for after in ACTIONS {
                    let mut source = prefix.to_owned();
                    let pre = append(&mut source, "    ", before);
                    source.push_str("    if (flag) {\n");
                    let then_move = append(&mut source, "        ", left);
                    let else_move = right.and_then(|action| {
                        source.push_str("    } else {\n");
                        append(&mut source, "        ", action)
                    });
                    source.push_str("    }\n");
                    let join = append(&mut source, "    ", after);
                    source.push_str("}\nfun main");
                    source.push_str(main);
                    assert_eq!(
                        replay(&source),
                        Ok([then_move, else_move].map(|arm| expected(&source, [pre, arm, join]))),
                        "{before:?} / {left:?} / {right:?} / {after:?}"
                    );
                }
            }
        }
    }
}
