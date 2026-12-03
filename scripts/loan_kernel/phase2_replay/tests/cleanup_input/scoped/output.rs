//! 普通打印发生在下一条所有权操作之前。析构打印由轨迹选中实际释放的构造实例。
use koven_offline_kernel::{
    cleanup::{
        ResourceId,
        trace::{self, Disposition},
    },
    input::{BlockId, Edge, Input, Span},
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Outputs {
    /// 块中每次打印之前已经发出的操作数，同一位置按源码顺序保存。
    pub(super) prints: BTreeMap<BlockId, Vec<(usize, Span)>>,
    pub(super) constructors: BTreeMap<ResourceId, Span>,
}

impl Outputs {
    pub(super) fn by_branch(&self, input: &Input) -> Result<BTreeMap<bool, Vec<Span>>, String> {
        let traces = trace::all_returns(input).map_err(|error| format!("{error:?}"))?;
        let mut branches = BTreeMap::new();
        for (path, events) in traces {
            let guard = path
                .windows(2)
                .find_map(|pair| match input.blocks[pair[0]].edge {
                    Edge::Branch(then_block, _) => Some(pair[1] == then_block),
                    _ => None,
                })
                .ok_or("missing guarded branch on return path")?;
            let mut events = events.into_iter().peekable();
            let mut literals = Vec::new();
            for (step, block) in path.iter().enumerate() {
                let mut prints = self.prints.get(block).into_iter().flatten().peekable();
                while let Some(event) = events.next_if(|event| event.step == step) {
                    while let Some((_, literal)) =
                        prints.next_if(|(before, _)| *before <= event.statement)
                    {
                        literals.push(*literal);
                    }
                    if !matches!(
                        event.disposition,
                        Disposition::StorageDead | Disposition::Return
                    ) {
                        return Err("expected a scoped release".into());
                    }
                    literals.push(
                        *self
                            .constructors
                            .get(&event.instance.site)
                            .ok_or("missing constructor literal for the released instance")?,
                    );
                }
                literals.extend(prints.map(|(_, literal)| *literal));
            }
            branches.insert(guard, literals);
        }
        Ok(branches)
    }
}
