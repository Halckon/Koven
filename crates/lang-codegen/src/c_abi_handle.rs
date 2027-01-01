//! Opaque resource handle (`class T`) metadata, validation, and deduplicated registry
//! for C ABI v0.5 (`typedef struct Koven_T Koven_T;` + `void T_free(Koven_T *handle)`).

use std::collections::BTreeMap;

use lang_frontend::{
    name_resolution::ValidatedCompilationUnitNames,
    type_checking::{CompilationUnitTypes, NominalKind},
};

use crate::ssa::model::{Module, SsaTypeId, SsaTypeKind};

use super::{CAbiError, symbols::validate_c_export_symbol_name};

/// Validated C ABI opaque handle definition emitted as `typedef struct Koven_T Koven_T;`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct COpaqueHandleDef {
    /// Source-level Koven `class` name (e.g. `Counter`).
    pub name: String,
    /// Public C opaque struct typedef name (e.g. `Koven_Counter`).
    pub c_typedef: String,
    /// Allocator-paired release symbol (e.g. `Counter_free`).
    pub free_symbol: String,
    /// Underlying SSA `HeapOwner` type id.
    pub(crate) ssa_type: SsaTypeId,
}

/// Optional source-level metadata for an SSA `HeapOwner` lowered from a Koven `class`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct COpaqueHandleMeta {
    pub(crate) name: String,
    pub(crate) is_generic: bool,
}

/// Extracts `class` names from frontend compilation-unit facts for SSA `HeapOwner` types.
pub(crate) fn extract_opaque_handle_metadata(
    module: &Module,
    names: &ValidatedCompilationUnitNames,
    types: &CompilationUnitTypes,
) -> BTreeMap<SsaTypeId, COpaqueHandleMeta> {
    let mut out = BTreeMap::new();
    let declarations = names.names().index().declarations();

    for (index, kind) in module.types.iter().enumerate() {
        let SsaTypeKind::HeapOwner {
            name, boxed: false, ..
        } = kind
        else {
            continue;
        };
        let Some(decl_idx) = parse_class_decl_index(name) else {
            continue;
        };
        let Some(decl) = declarations.get(decl_idx) else {
            continue;
        };
        let Some(nominal) = types
            .signatures()
            .declaration(decl.id())
            .and_then(|sig| sig.nominal())
        else {
            continue;
        };
        if nominal.kind() != NominalKind::Class {
            continue;
        }
        out.insert(
            SsaTypeId {
                module: module.id,
                index,
            },
            COpaqueHandleMeta {
                name: decl.name().to_owned(),
                is_generic: !nominal.type_parameters().is_empty(),
            },
        );
    }
    out
}

/// Parses `<decl_idx>` from synthetic SSA class names of the form `class#d<decl>.u<ty>`.
fn parse_class_decl_index(ssa_name: &str) -> Option<usize> {
    let rest = ssa_name.strip_prefix("class#d")?;
    let (decl_str, _) = rest.split_once(".u")?;
    decl_str.parse::<usize>().ok()
}

/// Registry that validates and deduplicates opaque handle types across an export plan.
#[derive(Default)]
pub(crate) struct COpaqueHandleRegistry<'a> {
    meta: Option<&'a BTreeMap<SsaTypeId, COpaqueHandleMeta>>,
    handles: Vec<COpaqueHandleDef>,
    by_ssa: BTreeMap<SsaTypeId, usize>,
    by_name: BTreeMap<String, SsaTypeId>,
}

impl<'a> COpaqueHandleRegistry<'a> {
    pub(crate) fn new(meta: Option<&'a BTreeMap<SsaTypeId, COpaqueHandleMeta>>) -> Self {
        Self {
            meta,
            handles: Vec::new(),
            by_ssa: BTreeMap::new(),
            by_name: BTreeMap::new(),
        }
    }

    pub(crate) fn finish(self) -> Vec<COpaqueHandleDef> {
        self.handles
    }

    /// Validates `ty_id` as a non-generic heap `class` opaque handle and registers it.
    pub(crate) fn register(
        &mut self,
        module: &Module,
        ty_id: SsaTypeId,
    ) -> Result<usize, Result<CAbiError, &'static str>> {
        if let Some(&existing) = self.by_ssa.get(&ty_id) {
            return Ok(existing);
        }
        let Some(SsaTypeKind::HeapOwner {
            name: ssa_name,
            boxed: false,
            ..
        }) = module.type_kind(ty_id)
        else {
            return Err(Err(
                "only non-boxed heap class opaque handles are supported",
            ));
        };
        let meta = self.meta.and_then(|map| map.get(&ty_id));
        if meta.is_some_and(|m| m.is_generic) {
            return Err(Err(
                "generic classes are excluded from C ABI opaque handles",
            ));
        }
        let name = meta
            .map(|m| m.name.as_str())
            .unwrap_or(ssa_name.as_str())
            .to_owned();
        if let Err(err) = validate_c_export_symbol_name(&name) {
            return Err(Ok(err));
        }
        let c_typedef = format!("Koven_{name}");
        if let Err(err) = validate_c_export_symbol_name(&c_typedef) {
            return Err(Ok(err));
        }
        let free_symbol = format!("{name}_free");
        if let Err(err) = validate_c_export_symbol_name(&free_symbol) {
            return Err(Ok(err));
        }
        if let Some(&prev_ssa) = self.by_name.get(&name)
            && prev_ssa != ty_id
        {
            return Err(Ok(CAbiError::DuplicateExportSymbol(c_typedef)));
        }

        let index = self.handles.len();
        self.handles.push(COpaqueHandleDef {
            name: name.clone(),
            c_typedef,
            free_symbol,
            ssa_type: ty_id,
        });
        self.by_ssa.insert(ty_id, index);
        self.by_name.insert(name, ty_id);
        Ok(index)
    }
}
