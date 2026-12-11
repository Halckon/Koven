//! 仅为首轮合法、整图拒绝的计数循环选择回边诊断。
use super::Counted;
use koven_offline_kernel::input::{BlockId, Edge, LocalId, Mode, Op, Span};
use koven_offline_kernel::{Failure, ownership::common_prior_move};
use std::collections::{BTreeMap, BTreeSet};

impl Counted {
    /// 只有整图证实的共同来源才能作为先前位置。查询受限时保留原诊断。
    pub(super) fn locate_backedge(&self, failure: &mut Failure) -> Result<Option<Span>, Failure> {
        let prior = common_prior_move(&self.input)?;
        if let Failure::Reject { local, span, .. } = failure {
            if let Some(origin) = prior {
                *span = origin;
            } else if let Some((site, root)) = self.first_backedge_move() {
                *local = root;
                *span = site;
            }
        }
        Ok(prior)
    }

    /// 只展开投影器支持的单轮形状。每条路径由前缀、可选的分支臂和公共后缀组成。
    fn round_paths(&self) -> Option<Vec<Vec<BlockId>>> {
        let blocks = &self.input.blocks;
        let Edge::Goto(header) = blocks[self.tail].edge else {
            return None;
        };
        let Edge::Branch(body, _) = blocks[header].edge else {
            return None;
        };
        if body == self.tail {
            return Some(vec![vec![body]]);
        }
        let Edge::Branch(yes, no) = blocks[body].edge else {
            return None;
        };
        let mut paths = Vec::new();
        for arm in [yes, no] {
            paths.push(match blocks[arm].edge {
                Edge::Return => vec![body, arm],
                Edge::Goto(next) if next == self.tail => vec![body, arm, next],
                _ => return None,
            });
        }
        Some(paths)
    }

    fn first_backedge_move(&self) -> Option<(Span, LocalId)> {
        let mut reads_entry = BTreeSet::new();
        let mut candidates = Vec::new();
        for path in self.round_paths()? {
            // 未登记表示还没读写。登记为 None 表示已写入，之前的消费已被覆盖。
            let mut last = BTreeMap::new();
            for step in path
                .iter()
                .flat_map(|&id| &self.input.blocks[id].statements)
            {
                let (read, write) = match &step.op {
                    Op::StorageLive(_) | Op::StorageDead(_) => continue,
                    Op::Init(to) | Op::ReplaceFresh(to) => (None, Some(*to)),
                    Op::Transfer { from, to } => (Some((*from, step.span)), Some(*to)),
                    Op::CallUnit {
                        callee, arguments, ..
                    } => {
                        let [param] = self.input.callees[*callee].as_slice() else {
                            return None;
                        };
                        if param.mode != Mode::Own {
                            return None;
                        }
                        let arg = arguments[0];
                        (Some((arg.local, arg.span)), None)
                    }
                    _ => return None,
                };
                if let Some((root, span)) = read {
                    let previous = last.insert(root, Some(span));
                    if previous.is_none() {
                        reads_entry.insert(root);
                    }
                }
                if let Some(root) = write {
                    last.insert(root, None);
                }
            }
            // 返回臂也可能先读上一轮的值，但不会把消费带回循环头。
            if path.last() == Some(&self.tail) {
                candidates.extend(
                    last.into_iter()
                        .filter_map(|(root, span)| Some((span?, root))),
                );
            }
        }
        candidates
            .into_iter()
            .filter(|(_, root)| !self.input.locals[*root].scoped && reads_entry.contains(root))
            .min()
    }
}
