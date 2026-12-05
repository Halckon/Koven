//! 普通打印发生在下一条所有权操作之前。析构打印由轨迹选中实际释放的构造实例。
use koven_offline_kernel::{
    cleanup::{
        ResourceId,
        trace::{self, Disposition},
    },
    input::{BlockId, Edge, Input, Op, Span},
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Outputs {
    /// 块中每次打印之前已经发出的操作数，同一位置按源码顺序保存。
    pub(super) prints: BTreeMap<BlockId, Vec<(usize, Span)>>,
    /// 只有已核实函数体只做字面量打印并正常返回的单 Own 参数调用才登记。
    pub(super) sinks: BTreeMap<usize, Vec<Span>>,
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
            branches.insert(guard, self.render(input, &path, events)?);
        }
        Ok(branches)
    }

    pub(super) fn straight(&self, input: &Input) -> Result<Vec<Span>, String> {
        let path = [input.entry];
        let events = trace::replay(input, &path).map_err(|error| format!("{error:?}"))?;
        self.render(input, &path, events)
    }

    fn render(
        &self,
        input: &Input,
        path: &[BlockId],
        events: Vec<trace::Event>,
    ) -> Result<Vec<Span>, String> {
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
                match event.disposition {
                    Disposition::Overwrite | Disposition::StorageDead | Disposition::Return => {}
                    Disposition::Own { argument: 0 } => {
                        let Op::CallUnit { callee, .. } =
                            &input.blocks[*block].statements[event.statement].op
                        else {
                            return Err("expected a direct call for the handed-off instance".into());
                        };
                        literals.extend(
                            self.sinks
                                .get(callee)
                                .ok_or("missing verified sink body for Own handoff")?,
                        );
                    }
                    _ => return Err("unsupported resource disposition in output replay".into()),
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
        Ok(literals)
    }
}
