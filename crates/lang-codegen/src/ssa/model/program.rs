//! Module ownership and top-level program storage.
use super::*;

pub(crate) struct Program {
    owner: ProgramOwner,
    pub(crate) modules: Vec<Module>,
}

impl Default for Program {
    fn default() -> Self {
        Self {
            owner: ProgramOwner(NEXT_PROGRAM_OWNER.fetch_add(1, Ordering::Relaxed)),
            modules: Vec::new(),
        }
    }
}

impl Program {
    pub(crate) fn add_module(&mut self, name: impl Into<String>) -> ModuleId {
        let id = ModuleId {
            owner: self.owner,
            index: self.modules.len(),
        };
        self.modules.push(Module {
            id,
            name: name.into(),
            types: Vec::new(),
            type_ids: BTreeMap::new(),
            named_type_ids: BTreeMap::new(),
            type_origins: BTreeMap::new(),
            functions: Vec::new(),
            deinits: BTreeMap::new(),
            map_results: BTreeMap::new(),
            nullable_maps: BTreeMap::new(),
            integer_ranges: BTreeMap::new(),
        });
        id
    }

    pub(crate) fn module(&self, id: ModuleId) -> Option<&Module> {
        (id.owner == self.owner)
            .then(|| self.modules.get(id.index()))
            .flatten()
    }

    pub(crate) fn module_mut(&mut self, id: ModuleId) -> Option<&mut Module> {
        (id.owner == self.owner)
            .then(|| self.modules.get_mut(id.index()))
            .flatten()
    }

    pub(crate) fn type_origin(&self, ty: SsaTypeId) -> Option<TypeOrigin> {
        self.module(ty.module())?.type_origin(ty)
    }
}
