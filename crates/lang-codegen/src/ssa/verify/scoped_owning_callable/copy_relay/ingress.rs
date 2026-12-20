//! A module-local index of all direct calls, retaining only unambiguous ingress.
use crate::ssa::model::{FunctionId, InstructionId, Module, Operation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa::verify::scoped_owning_callable) struct DirectIngress {
    pub(in crate::ssa::verify::scoped_owning_callable) caller: FunctionId,
    pub(in crate::ssa::verify::scoped_owning_callable) call: InstructionId,
    pub(in crate::ssa::verify::scoped_owning_callable) preceding: Option<InstructionId>,
}

#[derive(Clone, Copy, Default)]
enum Ingress {
    #[default]
    Absent,
    Unique(DirectIngress),
    Ambiguous,
}

pub(in crate::ssa::verify::scoped_owning_callable) struct DirectIngressIndex {
    module: crate::ssa::model::ModuleId,
    entries: Vec<Ingress>,
}

impl DirectIngressIndex {
    pub(in crate::ssa::verify::scoped_owning_callable) fn build(module: &Module) -> Self {
        let mut entries = vec![Ingress::Absent; module.functions.len()];
        let mut preceding = Vec::new();
        for caller in &module.functions {
            preceding.clear();
            preceding.resize(caller.instructions.len(), None);
            for block in &caller.blocks {
                for pair in block.instructions.windows(2) {
                    let next = pair[1];
                    if caller
                        .instruction(next)
                        .is_some_and(|call| call.block == block.id)
                        && let Some(slot) = preceding.get_mut(next.index())
                    {
                        *slot = Some(pair[0]);
                    }
                }
            }
            // Count calls even if not listed in a block. Structure verification
            // will reject such an instruction, but it cannot grant uniqueness.
            for instruction in &caller.instructions {
                let Operation::DirectCall { callee, .. } = instruction.operation else {
                    continue;
                };
                if callee.module() != module.id {
                    continue;
                }
                let Some(entry) = entries.get_mut(callee.index()) else {
                    continue;
                };
                *entry = match *entry {
                    Ingress::Absent => Ingress::Unique(DirectIngress {
                        caller: caller.id(),
                        call: instruction.id,
                        preceding: preceding.get(instruction.id.index()).copied().flatten(),
                    }),
                    Ingress::Unique(_) | Ingress::Ambiguous => Ingress::Ambiguous,
                };
            }
        }
        Self {
            module: module.id,
            entries,
        }
    }

    pub(in crate::ssa::verify::scoped_owning_callable) fn unique(
        &self,
        target: FunctionId,
    ) -> Option<DirectIngress> {
        if target.module() != self.module {
            return None;
        }
        match self.entries.get(target.index())? {
            Ingress::Unique(site) => Some(*site),
            Ingress::Absent | Ingress::Ambiguous => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssa::model::{EntityType, Origin, Program, ScalarConstant, SsaTypeKind};
    use lang_frontend::source::SourceMap;

    #[test]
    fn copy_relay_ingress_index_tracks_shared_driver_and_ambiguity() {
        let mut sources = SourceMap::default();
        let src = sources.add_source("ingress.ko", "test").unwrap();
        let origin = Origin::Source(sources.span(src, 0, 4).unwrap());
        let mut program = Program::default();
        let module_id = program.add_module("relay_index");
        let other_id = program.add_module("other");
        let foreign = program
            .module_mut(other_id)
            .unwrap()
            .add_function("foreign", vec![], origin.clone())
            .unwrap();
        let module = program.module_mut(module_id).unwrap();
        let unit = module.intern_type(SsaTypeKind::Unit);
        let driver_id = module
            .add_function("driver", vec![], origin.clone())
            .unwrap();
        let targets: Vec<_> = (0..64)
            .map(|n| {
                module
                    .add_function(format!("relay{n}"), vec![], origin.clone())
                    .unwrap()
            })
            .collect();
        let no_caller = module
            .add_function("unreferenced", vec![], origin.clone())
            .unwrap();
        let driver = module.function_mut(driver_id).unwrap();
        let first = driver.add_block(vec![], origin.clone()).unwrap();
        let second = driver.add_block(vec![], origin.clone()).unwrap();
        let call = |callee| Operation::DirectCall {
            callee,
            receiver: None,
            arguments: vec![],
        };
        let (boundary, _) = driver
            .append_instruction(second, call(targets[0]), vec![], origin.clone())
            .unwrap();
        let sites: Vec<_> = targets[1..]
            .iter()
            .copied()
            .map(|callee| {
                let (before, _) = driver
                    .append_instruction(
                        first,
                        Operation::Constant(ScalarConstant::Unit),
                        vec![EntityType::Value(unit)],
                        origin.clone(),
                    )
                    .unwrap();
                let (position, _) = driver
                    .append_instruction(first, call(callee), vec![], origin.clone())
                    .unwrap();
                DirectIngress {
                    caller: driver_id,
                    call: position,
                    preceding: Some(before),
                }
            })
            .collect();
        driver
            .append_instruction(second, call(targets[1]), vec![], origin.clone())
            .unwrap();
        driver
            .append_instruction(second, call(targets[1]), vec![], origin.clone())
            .unwrap();

        let index = DirectIngressIndex::build(module);
        assert_eq!(index.unique(no_caller), None);
        assert_eq!(index.unique(foreign), None);
        assert_eq!(index.unique(targets[1]), None);
        assert_eq!(
            index.unique(targets[0]),
            Some(DirectIngress {
                caller: driver_id,
                call: boundary,
                preceding: None,
            })
        );
        for (&target, &site) in targets[2..].iter().zip(&sites[1..]) {
            assert_eq!(index.unique(target), Some(site));
        }
    }
}
