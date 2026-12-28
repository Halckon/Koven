//! SPEC-1381 归根再借用的校验器正反例。源码形状写在各测试注释中。
use super::{
    loan_rebase_test_support::*,
    model::*,
    verify::{VerifyErrorKind, verify_program},
    verify_ownership::{AliasRoots, aliases::provider_lifetime},
};

/// 构造单个函数并校验，返回全部错误种类。
fn check(
    parameters: impl FnOnce(&Types) -> Vec<EntityType>,
    returns: impl FnOnce(&Types) -> Vec<SsaTypeId>,
    build: impl FnOnce(&mut Build<'_>, BlockId, Vec<EntityId>),
) -> Vec<VerifyErrorKind> {
    let mut fixture = Fixture::new();
    let (parameters, returns) = (parameters(&fixture.types), returns(&fixture.types));
    fixture.function("probe", returns, parameters, build);
    match verify_program(&fixture.program) {
        Ok(_) => Vec::new(),
        Err(errors) => errors.errors.into_iter().map(|error| error.kind).collect(),
    }
}

fn no_values(_: &Types) -> Vec<SsaTypeId> {
    Vec::new()
}

fn one_list(t: &Types) -> Vec<EntityType> {
    vec![shared(t.list)]
}

fn two_lists(t: &Types) -> Vec<EntityType> {
    vec![shared(t.list); 2]
}

fn underived() -> VerifyErrorKind {
    VerifyErrorKind::OperationContract {
        reason: "loan rebase requires a shared projection derived from its root loan",
    }
}

/// `borrow var cur = <first>; while (cur != null) { <body> }; end cur`，`list` 是入口形参。
/// `body` 得到循环体块、`cur` 与非空视图，返回下一轮的游标。
fn walk(
    b: &mut Build<'_>,
    entry: BlockId,
    first: EntityId,
    body: impl FnOnce(&mut Build<'_>, BlockId, EntityId, EntityId) -> EntityId,
) {
    let cursor = shared(b.types.node_opt);
    let (header, h) = b.block(vec![cursor]);
    let (inside, i) = b.block(vec![cursor, shared(b.types.node)]);
    let (done, d) = b.block(vec![cursor]);
    b.goto(entry, (header, &[first]));
    b.presence(header, h[0], (done, &[h[0]]), (inside, &[h[0]]));
    let next = body(b, inside, i[0], i[1]);
    b.goto(inside, (header, &[next]));
    b.end(done, d[0]);
    b.ret(done, &[]);
}

#[test]
fn existing_operations_cannot_carry_a_projected_loan_around_a_loop() {
    // 不归根时新 loan 依赖旧链：按任何次序都不能先结束旧 loan。
    let ended = check(one_list, no_values, |b, entry, p| {
        let first = b.field(entry, p[0], HEAD);
        walk(b, entry, first, |b, block, cursor, node| {
            let next = b.field(block, node, NEXT);
            b.end(block, node);
            b.end(block, cursor);
            next
        });
    });
    assert!(
        ended
            .iter()
            .any(|kind| matches!(kind, VerifyErrorKind::LoanDependencyActive { .. })),
        "{ended:?}"
    );
    // 留着旧 loan 过回边也不行：它们没有移交给下一轮。
    let kept = check(one_list, no_values, |b, entry, p| {
        let first = b.field(entry, p[0], HEAD);
        walk(b, entry, first, |b, block, _, node| {
            b.field(block, node, NEXT)
        });
    });
    assert!(
        kept.iter()
            .any(|kind| matches!(kind, VerifyErrorKind::ActiveLoanAtExit { .. })),
        "{kept:?}"
    );
    // 再借用只是换一个子 loan，父级仍是旧链。
    let reborrowed = check(one_list, no_values, |b, entry, p| {
        let first = b.field(entry, p[0], HEAD);
        walk(b, entry, first, |b, block, cursor, node| {
            let next = b.field(block, node, NEXT);
            let again = b.reborrow(block, next);
            for loan in [next, node, cursor] {
                b.end(block, loan);
            }
            again
        });
    });
    assert!(
        reborrowed
            .iter()
            .any(|kind| matches!(kind, VerifyErrorKind::LoanDependencyActive { .. })),
        "{reborrowed:?}"
    );
}

#[test]
fn a_rebased_cursor_walks_a_borrowed_parameter() {
    let errors = check(one_list, no_values, |b, entry, p| {
        let first = b.field(entry, p[0], HEAD);
        walk(b, entry, first, |b, block, cursor, node| {
            b.advance(block, p[0], cursor, node)
        });
    });
    assert_eq!(errors, []);
}

#[test]
fn an_alias_of_the_old_value_outlives_the_rebinding() {
    // `borrow val old = cur; cur = old.next; use(old)`：旧链晚于归根结束，仍可读取。
    let errors = check(one_list, no_values, |b, entry, p| {
        let first = b.field(entry, p[0], HEAD);
        walk(b, entry, first, |b, block, cursor, node| {
            let next = b.field(block, node, NEXT);
            let advanced = b.rebase(block, p[0], next);
            b.read(block, node, VALUE);
            for loan in [next, node, cursor] {
                b.end(block, loan);
            }
            advanced
        });
    });
    assert_eq!(errors, []);
}

#[test]
fn the_old_chain_is_unusable_once_ended() {
    let mut ended = None;
    let errors = check(one_list, no_values, |b, entry, p| {
        let first = b.field(entry, p[0], HEAD);
        walk(b, entry, first, |b, block, cursor, node| {
            let advanced = b.advance(block, p[0], cursor, node);
            b.read(block, node, VALUE);
            ended = Some(loan(node));
            advanced
        });
    });
    let inactive = VerifyErrorKind::LoanInactive {
        loan: ended.unwrap(),
    };
    assert!(errors.contains(&inactive), "{errors:?}");
}

#[test]
fn rebasing_does_not_relax_the_order_of_the_old_chain() {
    // 归根只切断结果与旧链的依赖，`next` 仍须先于 `node` 结束。
    let mut pair = None;
    let errors = check(one_list, no_values, |b, entry, p| {
        let first = b.field(entry, p[0], HEAD);
        walk(b, entry, first, |b, block, cursor, node| {
            let next = b.field(block, node, NEXT);
            let advanced = b.rebase(block, p[0], next);
            for loan in [node, next, cursor] {
                b.end(block, loan);
            }
            pair = Some((loan(node), loan(next)));
            advanced
        });
    });
    let (parent, dependent) = pair.unwrap();
    let expected = VerifyErrorKind::LoanDependencyActive { parent, dependent };
    assert!(errors.contains(&expected), "{errors:?}");
}

#[test]
fn the_source_must_be_projected_from_the_root() {
    // 来源属于另一个根。
    let foreign = check(two_lists, no_values, |b, entry, p| {
        let other = b.field(entry, p[1], HEAD);
        let rebased = b.rebase(entry, p[0], other);
        b.end(entry, rebased);
        b.end(entry, other);
        b.ret(entry, &[]);
    });
    assert_eq!(foreign, [underived()]);
    // 来源是 `root` 的兄弟字段：同一个 owner，但不在 `root` 覆盖的存储内。
    let sibling = check(one_list, no_values, |b, entry, p| {
        let spare = b.field(entry, p[0], SPARE);
        let head = b.field(entry, p[0], HEAD);
        let rebased = b.rebase(entry, spare, head);
        for loan in [rebased, head, spare] {
            b.end(entry, loan);
        }
        b.ret(entry, &[]);
    });
    assert_eq!(sibling, [underived()]);
    // 反向：把外层 loan 挂到自己的投影上。
    let inverted = check(one_list, no_values, |b, entry, p| {
        let whole = b.reborrow(entry, p[0]);
        let head = b.field(entry, whole, HEAD);
        let rebased = b.rebase(entry, head, whole);
        for loan in [rebased, head, whole] {
            b.end(entry, loan);
        }
        b.ret(entry, &[]);
    });
    assert_eq!(inverted, [underived()]);
}

#[test]
fn every_joined_source_must_reach_the_root() {
    // `borrow var cur = other.head; while (cur != null) { cur = cur.next }`，却归到 `list`：
    // 回边来源来自 `list`，首次进入的来源不是，并集必须拒绝。
    let mixed = check(two_lists, no_values, |b, entry, p| {
        let first = b.field(entry, p[1], HEAD);
        walk(b, entry, first, |b, block, cursor, node| {
            b.advance(block, p[0], cursor, node)
        });
    });
    assert_eq!(mixed, [underived()]);
    // 根自己由两条路径选出：没有唯一来源，不能证明来源在哪一个根内。
    let ambiguous = check(
        |t| vec![shared(t.list), shared(t.list), EntityType::Value(t.boolean)],
        no_values,
        |b, entry, p| {
            let list = shared(b.types.list);
            let (left, _) = b.block(vec![]);
            let (right, _) = b.block(vec![]);
            let (join, j) = b.block(vec![list]);
            b.split(entry, p[2], (left, &[]), (right, &[]));
            for (block, source) in [(left, p[0]), (right, p[1])] {
                let chosen = b.reborrow(block, source);
                b.goto(block, (join, &[chosen]));
            }
            let head = b.field(join, j[0], HEAD);
            let rebased = b.rebase(join, j[0], head);
            for loan in [rebased, head, j[0]] {
                b.end(join, loan);
            }
            b.ret(join, &[]);
        },
    );
    assert_eq!(ambiguous, [underived()]);
}

#[test]
fn a_cursor_from_an_earlier_iteration_cannot_join_a_new_root() {
    // 每轮新建 `owner` 并以同一条指令建立根；回边带来的是上一轮实例的游标，静态来源却与本轮的根相同。
    // 首次进入的来源在循环外，因此归根被拒绝。
    let errors = check(
        |t| vec![shared(t.list), EntityType::Value(t.boolean)],
        no_values,
        |b, entry, p| {
            let cursor = shared(b.types.node_opt);
            let flag = EntityType::Value(b.types.boolean);
            let (header, h) = b.block(vec![cursor, flag]);
            let (done, d) = b.block(vec![cursor]);
            let first = b.field(entry, p[0], HEAD);
            b.goto(entry, (header, &[first, p[1]]));
            let owner = b.list(header, &[1]);
            let root = b.borrow(header, owner, LoanKind::Shared);
            let stale = b.rebase(header, root, h[0]);
            b.end(header, stale);
            b.end(header, h[0]);
            let head = b.field(header, root, HEAD);
            let next = b.rebase(header, root, head);
            b.end(header, head);
            b.split(header, h[1], (header, &[next, h[1]]), (done, &[next]));
            b.end(done, d[0]);
            b.ret(done, &[]);
        },
    );
    assert!(errors.contains(&underived()), "{errors:?}");
}

#[test]
fn only_owned_storage_projections_may_be_rebased() {
    // 借用调用的结果不在首批范围，即使它的来源就是 `root`。
    let mut fixture = Fixture::new();
    let t = fixture.types;
    let view = fixture.function("view", vec![t.list], vec![shared(t.list)], |b, entry, p| {
        b.function.borrow_return = Some(0);
        let result = b.reborrow(entry, p[0]);
        b.borrow_return(entry, result);
    });
    fixture.function("probe", vec![], vec![shared(t.list)], |b, entry, p| {
        let result = b.op(
            entry,
            Operation::BorrowCall {
                callee: view,
                arguments: vec![p[0]],
                source: loan(p[0]),
            },
            shared(t.list),
        );
        let rebased = b.rebase(entry, p[0], result);
        b.end(entry, rebased);
        b.end(entry, result);
        b.ret(entry, &[]);
    });
    let errors = verify_program(&fixture.program).unwrap_err().errors;
    let kinds: Vec<_> = errors.into_iter().map(|error| error.kind).collect();
    assert_eq!(kinds, [underived()]);
}

mod projected_call;

#[test]
fn the_root_must_be_live_and_outlive_the_cursor() {
    // 根已结束。
    let mut root = None;
    let ended = check(one_list, no_values, |b, entry, p| {
        let whole = b.reborrow(entry, p[0]);
        let head = b.field(entry, p[0], HEAD);
        b.end(entry, whole);
        root = Some(loan(whole));
        let rebased = b.rebase(entry, whole, head);
        b.end(entry, rebased);
        b.end(entry, head);
        b.ret(entry, &[]);
    });
    let inactive = VerifyErrorKind::LoanInactive {
        loan: root.unwrap(),
    };
    assert!(ended.contains(&inactive), "{ended:?}");
    // 来源已结束。
    let mut source = None;
    let stale = check(one_list, no_values, |b, entry, p| {
        let head = b.field(entry, p[0], HEAD);
        b.end(entry, head);
        source = Some(loan(head));
        let rebased = b.rebase(entry, p[0], head);
        b.end(entry, rebased);
        b.ret(entry, &[]);
    });
    let inactive = VerifyErrorKind::LoanInactive {
        loan: source.unwrap(),
    };
    assert!(stale.contains(&inactive), "{stale:?}");
    // 旧链全部结束后，根仍不能先于归根结果结束。
    let mut pair = None;
    let early = check(one_list, no_values, |b, entry, p| {
        let whole = b.reborrow(entry, p[0]);
        let head = b.field(entry, whole, HEAD);
        let rebased = b.rebase(entry, whole, head);
        b.end(entry, head);
        b.end(entry, whole);
        b.end(entry, rebased);
        b.ret(entry, &[]);
        pair = Some((loan(whole), loan(rebased)));
    });
    let (parent, dependent) = pair.unwrap();
    let dependency = VerifyErrorKind::LoanDependencyActive { parent, dependent };
    assert!(early.contains(&dependency), "{early:?}");
    // 漏掉归根结果的结束同样报告。
    let mut leaked = None;
    let missing = check(one_list, no_values, |b, entry, p| {
        let head = b.field(entry, p[0], HEAD);
        let rebased = b.rebase(entry, p[0], head);
        b.end(entry, head);
        b.ret(entry, &[]);
        leaked = Some(loan(rebased));
    });
    let active = VerifyErrorKind::ActiveLoanAtExit {
        loan: leaked.unwrap(),
    };
    assert_eq!(missing, [active]);
}

#[test]
fn both_liveness_analyses_reject_an_ended_operand() {
    // 逐块状态与路径敏感世系是两套独立分析，各自都须报告，不能只靠另一套兜底。
    for end_root in [true, false] {
        let mut fixture = Fixture::new();
        let list = fixture.types.list;
        let mut ended = None;
        let id = fixture.function("probe", vec![], vec![shared(list)], |b, entry, p| {
            let whole = b.reborrow(entry, p[0]);
            let head = b.field(entry, p[0], HEAD);
            let (operand, root, other) = if end_root {
                (whole, whole, head)
            } else {
                (head, p[0], whole)
            };
            b.end(entry, operand);
            let rebased = b.rebase(entry, root, head);
            b.end(entry, rebased);
            b.end(entry, other);
            b.ret(entry, &[]);
            ended = Some(loan(operand));
        });
        let kind = VerifyErrorKind::LoanInactive {
            loan: ended.unwrap(),
        };
        let function = fixture.program.module(fixture.module).unwrap();
        let function = function.function(id).unwrap();
        let mut lineage = Vec::new();
        provider_lifetime::verify(function, &mut lineage);
        let all = verify_program(&fixture.program).unwrap_err().errors;
        let count = |errors: &[super::verify::VerifyError]| {
            errors.iter().filter(|error| error.kind == kind).count()
        };
        assert_eq!((count(&lineage), count(&all)), (1, 2), "{all:?}");
    }
}

#[test]
fn a_rebased_loan_still_aliases_the_real_owner() {
    // 只看别名、不看 `root` 是否活跃的分析依赖这一事实。
    let mut fixture = Fixture::new();
    let mut entities = None;
    let id = fixture.function("probe", vec![], vec![], |b, entry, _| {
        let owner = b.list(entry, &[1]);
        let other = b.list(entry, &[2]);
        let root = b.borrow(entry, owner, LoanKind::Shared);
        let head = b.field(entry, root, HEAD);
        let rebased = b.rebase(entry, root, head);
        entities = Some((owner, other, rebased));
        for loan in [rebased, head, root] {
            b.end(entry, loan);
        }
        for owner in [owner, other] {
            let owner = value(owner);
            b.effect(entry, Operation::Drop { owner });
        }
        b.ret(entry, &[]);
    });
    verify_program(&fixture.program).unwrap();
    let (owner, other, rebased) = entities.unwrap();
    let function = fixture.program.module(fixture.module).unwrap();
    let aliases = AliasRoots::compute(function.function(id).unwrap());
    assert!(aliases.overlap(owner, rebased));
    assert!(!aliases.overlap(other, rebased));
}

#[test]
fn rebase_operands_are_shared_and_keep_the_source_type() {
    let exclusive_root = check(
        |t| vec![exclusive(t.list)],
        no_values,
        |b, entry, p| {
            let head = b.field(entry, p[0], HEAD);
            let rebased = b.rebase(entry, p[0], head);
            b.end(entry, rebased);
            b.end(entry, head);
            b.ret(entry, &[]);
        },
    );
    assert!(!exclusive_root.is_empty());
    let retyped = check(one_list, no_values, |b, entry, p| {
        let head = b.field(entry, p[0], HEAD);
        let ty = shared(b.types.node);
        let rebased = b.op(
            entry,
            Operation::SharedLoanRebase {
                root: loan(p[0]),
                source: loan(head),
            },
            ty,
        );
        b.end(entry, rebased);
        b.end(entry, head);
        b.ret(entry, &[]);
    });
    assert!(!retyped.is_empty());
}

/// 旧链已全部结束、只剩 `root` 与归根结果时，对真实 owner 执行 `access`。
fn with_local_owner(
    release_first: bool,
    access: impl FnOnce(&mut Build<'_>, BlockId, EntityId),
) -> Vec<VerifyErrorKind> {
    check(
        |_| vec![],
        no_values,
        |b, entry, _| {
            let owner = b.list(entry, &[1, 2]);
            let root = b.borrow(entry, owner, LoanKind::Shared);
            let head = b.field(entry, root, HEAD);
            let cursor = b.rebase(entry, root, head);
            b.end(entry, head);
            if release_first {
                b.end(entry, cursor);
                b.end(entry, root);
                access(b, entry, owner);
            } else {
                access(b, entry, owner);
                b.end(entry, cursor);
                b.end(entry, root);
            }
            b.ret(entry, &[]);
        },
    )
}

#[test]
fn the_root_owner_stays_frozen_until_the_cursor_ends() {
    let mutate = |b: &mut Build<'_>, block, owner| {
        let access = b.borrow(block, owner, LoanKind::Exclusive);
        let number = b.int(block, 7);
        b.effect(
            block,
            Operation::HeapFieldReplace {
                receiver: loan(access),
                field: COUNT,
                value: value(number),
            },
        );
        b.end(block, access);
    };
    let drop = |b: &mut Build<'_>, block, owner| {
        b.effect(
            block,
            Operation::Drop {
                owner: value(owner),
            },
        );
    };
    let released = with_local_owner(true, |b, block, owner| {
        mutate(b, block, owner);
        drop(b, block, owner);
    });
    assert_eq!(released, []);
    let mutated = with_local_owner(false, |b, block, owner| {
        mutate(b, block, owner);
        drop(b, block, owner);
    });
    assert!(
        mutated
            .iter()
            .any(|kind| matches!(kind, VerifyErrorKind::BorrowConflict { .. })),
        "{mutated:?}"
    );
    let dropped = with_local_owner(false, drop);
    assert!(
        dropped
            .iter()
            .any(|kind| matches!(kind, VerifyErrorKind::OwnerLoanConflict { .. })),
        "{dropped:?}"
    );
}

/// `inout list`：以形参的共享再借用为根。`access` 在旧链结束、游标仍存活时执行。
fn with_inout_root(
    release_first: bool,
    access: impl FnOnce(&mut Build<'_>, BlockId, EntityId),
) -> Vec<VerifyErrorKind> {
    check(
        |t| vec![exclusive(t.list)],
        no_values,
        |b, entry, p| {
            let root = b.reborrow(entry, p[0]);
            let head = b.field(entry, root, HEAD);
            let cursor = b.rebase(entry, root, head);
            b.end(entry, head);
            if release_first {
                b.end(entry, cursor);
                b.end(entry, root);
                access(b, entry, p[0]);
            } else {
                access(b, entry, p[0]);
                b.end(entry, cursor);
                b.end(entry, root);
            }
            b.ret(entry, &[]);
        },
    )
}

#[test]
fn an_inout_parent_is_suspended_while_its_cursor_lives() {
    let replace_field = |b: &mut Build<'_>, block, parent| {
        let number = b.int(block, 7);
        b.effect(
            block,
            Operation::HeapFieldReplace {
                receiver: loan(parent),
                field: COUNT,
                value: value(number),
            },
        );
    };
    let replace_whole = |b: &mut Build<'_>, block, parent| {
        let fresh = b.list(block, &[3]);
        b.effect(
            block,
            Operation::LoanReplace {
                loan: loan(parent),
                value: value(fresh),
            },
        );
    };
    let reborrow_exclusive = |b: &mut Build<'_>, block, parent| {
        let ty = exclusive(b.types.list);
        let source = loan(parent);
        let again = b.op(block, Operation::ExclusiveRootReborrow { source }, ty);
        b.end(block, again);
    };
    assert_eq!(with_inout_root(true, replace_field), []);
    assert_eq!(with_inout_root(true, replace_whole), []);
    assert_eq!(with_inout_root(true, reborrow_exclusive), []);
    for errors in [
        with_inout_root(false, replace_field),
        with_inout_root(false, replace_whole),
        with_inout_root(false, reborrow_exclusive),
    ] {
        assert!(!errors.is_empty(), "exclusive access under a live cursor");
    }
}
