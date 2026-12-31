//! Pure-scalar `Copyable` POD `struct` (`value class`) metadata, validation,
//! and topological registration for C ABI v0.3.

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend::{
    name_resolution::ValidatedCompilationUnitNames,
    type_checking::{CompilationUnitTypes, NominalKind},
};

use crate::ssa::model::{Module, Ownership, SsaTypeId, SsaTypeKind};

use super::{
    CAbiError, CScalarType,
    symbols::{validate_c_export_symbol_name, validate_c_field_name},
};

/// Type of one field inside a C ABI POD `struct`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CPodFieldType {
    /// Fixed-width numeric scalar (`int8_t`..`uint64_t`, `float`, `double`).
    Scalar(CScalarType),
    /// Nested POD struct referenced by index into `CLibraryExportPlan::pod_structs`.
    Struct(usize),
}

/// One named field inside a C ABI POD `struct`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CPodField {
    /// Validated C11/C++17 field identifier.
    pub name: String,
    /// Field type (numeric scalar or nested POD struct).
    pub ty: CPodFieldType,
}

/// Validated C ABI POD `struct` definition emitted as `typedef struct { ... } Name;`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CPodStructDef {
    /// Validated C11/C++17 `typedef` name.
    pub name: String,
    /// Underlying SSA aggregate type id.
    pub(crate) ssa_type: SsaTypeId,
    /// Ordered fields matching the LLVM non-packed struct layout 1-to-1.
    pub fields: Vec<CPodField>,
}

impl CPodStructDef {
    /// Computes the natural C11/SysV-AMD64/AAPCS64 `(size_bytes, alignment)` layout of this struct.
    #[must_use]
    pub fn layout(&self, pod_structs: &[CPodStructDef]) -> (usize, usize) {
        let mut offset = 0usize;
        let mut max_align = 1usize;
        for field in &self.fields {
            let (f_size, f_align) = match field.ty {
                CPodFieldType::Scalar(scalar) => (scalar.size_bytes(), scalar.alignment()),
                CPodFieldType::Struct(nested_idx) => pod_structs[nested_idx].layout(pod_structs),
            };
            max_align = max_align.max(f_align);
            let rem = offset % f_align;
            if rem != 0 {
                offset += f_align - rem;
            }
            offset += f_size;
        }
        let tail = offset % max_align;
        if tail != 0 {
            offset += max_align - tail;
        }
        (offset, max_align)
    }

    /// Returns true if this struct or any nested POD struct contains a `Char` field.
    #[must_use]
    pub fn has_char_field(&self, pod_structs: &[CPodStructDef]) -> bool {
        self.fields.iter().any(|field| match field.ty {
            CPodFieldType::Scalar(CScalarType::Char) => true,
            CPodFieldType::Scalar(_) => false,
            CPodFieldType::Struct(nested_idx) => {
                pod_structs[nested_idx].has_char_field(pod_structs)
            }
        })
    }

    /// Returns true if this struct or any nested POD struct contains a `Boolean` field.
    #[must_use]
    pub fn has_bool_field(&self, pod_structs: &[CPodStructDef]) -> bool {
        self.fields.iter().any(|field| match field.ty {
            CPodFieldType::Scalar(CScalarType::Bool) => true,
            CPodFieldType::Scalar(_) => false,
            CPodFieldType::Struct(nested_idx) => {
                pod_structs[nested_idx].has_bool_field(pod_structs)
            }
        })
    }
}

/// Optional source-level metadata for an SSA `Aggregate` lowered from a Koven `value class`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CPodStructMeta {
    pub(crate) name: String,
    pub(crate) field_names: Vec<String>,
    pub(crate) is_generic: bool,
}

/// Extracts `value class` struct and field names from frontend compilation-unit facts.
pub(crate) fn extract_pod_struct_metadata(
    module: &Module,
    names: &ValidatedCompilationUnitNames,
    types: &CompilationUnitTypes,
) -> BTreeMap<SsaTypeId, CPodStructMeta> {
    let mut out = BTreeMap::new();
    let declarations = names.names().index().declarations();
    let source_units = names.names().source_units();

    for (index, kind) in module.types.iter().enumerate() {
        let SsaTypeKind::Aggregate {
            name,
            fields,
            ownership: Ownership::Copyable,
        } = kind
        else {
            continue;
        };
        let Some(decl_idx) = parse_value_class_decl_index(name) else {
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
        if nominal.kind() != NominalKind::ValueClass {
            continue;
        }
        let is_generic = !nominal.type_parameters().is_empty();
        let mut field_names = Vec::with_capacity(nominal.fields().len());
        for field in nominal.fields() {
            let sym = field.symbol();
            if let Some(name) = source_units
                .get(sym.source_unit().index())
                .and_then(|su| su.resolution().symbols().get(sym.symbol().index()))
                .map(|s| s.name().to_owned())
            {
                field_names.push(name);
            }
        }
        if field_names.len() == fields.len() {
            out.insert(
                SsaTypeId {
                    module: module.id,
                    index,
                },
                CPodStructMeta {
                    name: decl.name().to_owned(),
                    field_names,
                    is_generic,
                },
            );
        }
    }
    out
}

/// Parses `<decl_idx>` from synthetic SSA aggregate names of the form `value#d<decl>.u<ty>`.
fn parse_value_class_decl_index(ssa_name: &str) -> Option<usize> {
    let rest = ssa_name.strip_prefix("value#d")?;
    let (decl_str, _) = rest.split_once(".u")?;
    decl_str.parse::<usize>().ok()
}

/// Topological registry that validates and deduplicates POD structs across an export plan.
#[derive(Default)]
pub(crate) struct CPodStructRegistry<'a> {
    meta: Option<&'a BTreeMap<SsaTypeId, CPodStructMeta>>,
    structs: Vec<CPodStructDef>,
    by_ssa: BTreeMap<SsaTypeId, usize>,
    by_name: BTreeMap<String, SsaTypeId>,
}

impl<'a> CPodStructRegistry<'a> {
    pub(crate) fn new(meta: Option<&'a BTreeMap<SsaTypeId, CPodStructMeta>>) -> Self {
        Self {
            meta,
            structs: Vec::new(),
            by_ssa: BTreeMap::new(),
            by_name: BTreeMap::new(),
        }
    }

    pub(crate) fn has_bool_field(&self, index: usize) -> bool {
        self.structs[index].has_bool_field(&self.structs)
    }

    pub(crate) fn finish(self) -> Vec<CPodStructDef> {
        self.structs
    }

    /// Validates `ty_id` as a pure-numeric `Copyable` POD struct and registers it (and any
    /// nested POD structs) in post-order topological order.
    pub(crate) fn register(
        &mut self,
        module: &Module,
        ty_id: SsaTypeId,
    ) -> Result<usize, Result<CAbiError, &'static str>> {
        let mut visiting = BTreeSet::new();
        self.register_inner(module, ty_id, &mut visiting)
    }

    fn register_inner(
        &mut self,
        module: &Module,
        ty_id: SsaTypeId,
        visiting: &mut BTreeSet<SsaTypeId>,
    ) -> Result<usize, Result<CAbiError, &'static str>> {
        if let Some(&existing) = self.by_ssa.get(&ty_id) {
            return Ok(existing);
        }
        if !visiting.insert(ty_id) {
            return Err(Err("recursive value classes are excluded from C ABI"));
        }
        let result = self.register_aggregate(module, ty_id, visiting);
        visiting.remove(&ty_id);
        result
    }

    fn register_aggregate(
        &mut self,
        module: &Module,
        ty_id: SsaTypeId,
        visiting: &mut BTreeSet<SsaTypeId>,
    ) -> Result<usize, Result<CAbiError, &'static str>> {
        if module.integer_range_endpoint(ty_id).is_some()
            || module.presence_payload_type(ty_id).is_some()
        {
            return Err(Err("synthetic internal aggregates are excluded from C ABI"));
        }
        let Some(SsaTypeKind::Aggregate {
            name: ssa_name,
            fields,
            ownership,
        }) = module.type_kind(ty_id)
        else {
            return Err(Err("only Copyable numeric POD value classes are supported"));
        };
        if *ownership != Ownership::Copyable {
            return Err(Err(
                "non-Copyable aggregates with owned fields are excluded from C ABI",
            ));
        }
        if fields.is_empty() {
            return Err(Err("empty (zero-sized) aggregates are excluded from C ABI"));
        }

        let meta = self.meta.and_then(|map| map.get(&ty_id));
        if meta.is_some_and(|m| m.is_generic) {
            return Err(Err("generic value classes are excluded from C ABI"));
        }
        let struct_name = meta
            .map(|m| m.name.as_str())
            .unwrap_or(ssa_name.as_str())
            .to_owned();
        if let Err(err) = validate_c_export_symbol_name(&struct_name) {
            return Err(Ok(err));
        }
        if let Some(&prev_ssa) = self.by_name.get(&struct_name)
            && prev_ssa != ty_id
        {
            return Err(Ok(CAbiError::DuplicateExportSymbol(struct_name)));
        }

        let mut pod_fields = Vec::with_capacity(fields.len());
        let mut seen_fields = BTreeSet::new();
        for (idx, &field_ssa_ty) in fields.iter().enumerate() {
            let field_name = meta
                .and_then(|m| m.field_names.get(idx))
                .cloned()
                .unwrap_or_else(|| format!("field{idx}"));
            if let Err(err) = validate_c_field_name(&field_name) {
                return Err(Ok(err));
            }
            if !seen_fields.insert(field_name.clone()) {
                return Err(Ok(CAbiError::InvalidCIdentifier(field_name)));
            }
            let Some(field_kind) = module.type_kind(field_ssa_ty) else {
                return Err(Err("unknown SSA type id in POD struct field"));
            };
            let field_ty = if let Some(scalar) = CScalarType::from_ssa_kind(field_kind) {
                CPodFieldType::Scalar(scalar)
            } else if matches!(field_kind, SsaTypeKind::Aggregate { .. }) {
                let nested_idx = self.register_inner(module, field_ssa_ty, visiting)?;
                CPodFieldType::Struct(nested_idx)
            } else {
                return Err(Err(
                    "POD struct fields must be fixed-width numeric scalars, Boolean, Char, or nested POD structs",
                ));
            };
            pod_fields.push(CPodField {
                name: field_name,
                ty: field_ty,
            });
        }

        let index = self.structs.len();
        self.structs.push(CPodStructDef {
            name: struct_name.clone(),
            ssa_type: ty_id,
            fields: pod_fields,
        });
        self.by_ssa.insert(ty_id, index);
        self.by_name.insert(struct_name, ty_id);
        Ok(index)
    }
}
