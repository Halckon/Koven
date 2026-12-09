//! `SignatureEntry` 构造与签名格式化辅助（独立拆分以保持 `signature_help.rs` 精简）。

use std::collections::BTreeMap;

use lang_frontend::{
    name_resolution::{CompilationUnitNames, UnitSymbolId},
    type_checking::{
        CompilationUnitTypes, ParameterMode, UnitCallableSignature, UnitFieldSignature, UnitTypeId,
    },
};
use lsp_types::{ParameterInformation, ParameterLabel, SignatureInformation};

use crate::ide_features::{format_unit_type, format_unit_type_with_substitutions};

pub(super) struct SignatureEntry {
    pub(super) info: SignatureInformation,
    pub(super) param_names: Vec<String>,
}

pub(super) fn fields_constructor_signature_entry(
    name: &str,
    fields: &[UnitFieldSignature],
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
) -> SignatureEntry {
    let mut params = Vec::with_capacity(fields.len());
    let mut param_labels = Vec::with_capacity(fields.len());
    let mut param_names = Vec::with_capacity(fields.len());
    for field in fields {
        let ty = format_unit_type(field.ty(), typed, names).unwrap_or_else(|| "?".to_owned());
        let label = format!("{}: {ty}", field.name());
        param_names.push(field.name().to_owned());
        param_labels.push(label.clone());
        params.push(ParameterInformation {
            label: ParameterLabel::Simple(label),
            documentation: None,
        });
    }
    SignatureEntry {
        info: SignatureInformation {
            label: format!("{name}({})", param_labels.join(", ")),
            documentation: None,
            parameters: Some(params),
            active_parameter: None,
        },
        param_names,
    }
}

pub(super) fn callable_signature_entry(
    callable: &UnitCallableSignature,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
) -> SignatureEntry {
    callable_signature_entry_with_substitutions(callable, typed, names, &[])
}

pub(super) fn callable_signature_entry_with_substitutions(
    callable: &UnitCallableSignature,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    substitutions: &[BTreeMap<UnitSymbolId, UnitTypeId>],
) -> SignatureEntry {
    let mut params = Vec::with_capacity(callable.parameters().len());
    let mut param_labels = Vec::with_capacity(callable.parameters().len());
    let mut param_names = Vec::with_capacity(callable.parameters().len());
    for param in callable.parameters() {
        let pname = param.name().unwrap_or("_");
        let ty = format_unit_type_with_substitutions(param.ty(), typed, names, substitutions)
            .unwrap_or_else(|| "?".to_owned());
        let mode = match param.mode() {
            ParameterMode::Value => "own ",
            ParameterMode::Borrow => "",
            ParameterMode::Inout => "inout ",
        };
        let label = format!("{mode}{pname}: {ty}");
        param_names.push(pname.to_owned());
        param_labels.push(label.clone());
        params.push(ParameterInformation {
            label: ParameterLabel::Simple(label),
            documentation: None,
        });
    }
    let ret =
        format_unit_type_with_substitutions(callable.return_type(), typed, names, substitutions)
            .unwrap_or_else(|| "Unit".to_owned());
    let receiver_prefix = match callable.receiver().map(|r| r.mode()) {
        Some(ParameterMode::Value) => "own ",
        Some(ParameterMode::Inout) => "inout ",
        Some(ParameterMode::Borrow) | None => "",
    };
    SignatureEntry {
        info: SignatureInformation {
            label: format!(
                "{receiver_prefix}fun {}({}): {ret}",
                callable.name(),
                param_labels.join(", ")
            ),
            documentation: None,
            parameters: Some(params),
            active_parameter: None,
        },
        param_names,
    }
}
