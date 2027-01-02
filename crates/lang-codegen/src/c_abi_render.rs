//! Public C11/C++17 header and linker symbol-script rendering for `CLibraryExportPlan`.

use std::collections::BTreeSet;

use super::{
    CCallbackSignature, CFnAbiPlan, CLibraryExportPlan, COpaqueHandleDef, CParamPassing,
    CPodFieldType, CPodStructDef, CResultPlan, symbols,
};

pub(super) fn fresh_c_param_name(
    base: &str,
    typedef_names: &BTreeSet<&str>,
    used: &mut BTreeSet<String>,
) -> String {
    if !typedef_names.contains(base) && used.insert(base.to_owned()) {
        return base.to_owned();
    }
    let mut suffix = 0usize;
    loop {
        let candidate = if suffix == 0 {
            format!("{base}_p")
        } else {
            format!("{base}_p{suffix}")
        };
        if !typedef_names.contains(candidate.as_str()) && used.insert(candidate.clone()) {
            return candidate;
        }
        suffix += 1;
    }
}

fn fresh_c_slice_names(
    stem: &str,
    typedef_names: &BTreeSet<&str>,
    used: &mut BTreeSet<String>,
) -> (String, String) {
    let mut suffix = 0usize;
    loop {
        let (ptr_name, len_name) = if suffix == 0 {
            (format!("{stem}_ptr"), format!("{stem}_len"))
        } else {
            (
                format!("{stem}_p{suffix}_ptr"),
                format!("{stem}_p{suffix}_len"),
            )
        };
        if !typedef_names.contains(ptr_name.as_str())
            && !typedef_names.contains(len_name.as_str())
            && !used.contains(&ptr_name)
            && !used.contains(&len_name)
        {
            used.insert(ptr_name.clone());
            used.insert(len_name.clone());
            return (ptr_name, len_name);
        }
        suffix += 1;
    }
}

fn fresh_c_nullable_inout_names(
    stem: &str,
    typedef_names: &BTreeSet<&str>,
    used: &mut BTreeSet<String>,
) -> (String, String) {
    let mut suffix = 0usize;
    loop {
        let (val_name, present_name) = if suffix == 0 {
            (format!("{stem}_val"), format!("{stem}_present"))
        } else {
            (
                format!("{stem}_p{suffix}_val"),
                format!("{stem}_p{suffix}_present"),
            )
        };
        if !typedef_names.contains(val_name.as_str())
            && !typedef_names.contains(present_name.as_str())
            && !used.contains(&val_name)
            && !used.contains(&present_name)
        {
            used.insert(val_name.clone());
            used.insert(present_name.clone());
            return (val_name, present_name);
        }
        suffix += 1;
    }
}

fn fresh_c_inout_string_names(
    stem: &str,
    typedef_names: &BTreeSet<&str>,
    used: &mut BTreeSet<String>,
) -> (String, String, String) {
    let mut suffix = 0usize;
    loop {
        let (ptr_name, cap_name, len_name) = if suffix == 0 {
            (
                format!("{stem}_ptr"),
                format!("{stem}_cap"),
                format!("{stem}_len"),
            )
        } else {
            (
                format!("{stem}_p{suffix}_ptr"),
                format!("{stem}_p{suffix}_cap"),
                format!("{stem}_p{suffix}_len"),
            )
        };
        if !typedef_names.contains(ptr_name.as_str())
            && !typedef_names.contains(cap_name.as_str())
            && !typedef_names.contains(len_name.as_str())
            && !used.contains(&ptr_name)
            && !used.contains(&cap_name)
            && !used.contains(&len_name)
        {
            used.insert(ptr_name.clone());
            used.insert(cap_name.clone());
            used.insert(len_name.clone());
            return (ptr_name, cap_name, len_name);
        }
        suffix += 1;
    }
}

fn pod_contract_tag(pod_structs: &[CPodStructDef], idx: usize) -> &'static str {
    let s = &pod_structs[idx];
    match (s.has_char_field(pod_structs), s.has_bool_field(pod_structs)) {
        (true, true) => " (Unicode, bool-normalized)",
        (true, false) => " (Unicode)",
        (false, true) => " (bool-normalized)",
        (false, false) => "",
    }
}

fn pod_slice_constraint_suffix(pod_structs: &[CPodStructDef], idx: usize) -> &'static str {
    let s = &pod_structs[idx];
    match (s.has_char_field(pod_structs), s.has_bool_field(pod_structs)) {
        (true, true) => ", Unicode, bool bytes must be 0/1",
        (true, false) => ", Unicode",
        (false, true) => ", bool bytes must be 0/1",
        (false, false) => "",
    }
}

impl CFnAbiPlan {
    /// Returns a concise single-line C comment documenting runtime boundary contracts
    /// (nullability, alignment, UTF-8/Unicode validation, and out-parameter status codes),
    /// or `None` when the function has only plain non-`Char` value parameters and return.
    #[must_use]
    pub fn render_c_contract_comment(
        &self,
        pod_structs: &[CPodStructDef],
        opaque_handles: &[COpaqueHandleDef],
        callbacks: &[CCallbackSignature],
    ) -> Option<String> {
        let mut notes: Vec<String> = Vec::new();
        for param in &self.parameters {
            match param.passing {
                CParamPassing::ByValue => {
                    if param.ty == Some(super::CScalarType::Char) {
                        notes.push(format!("{} Unicode scalar", param.name));
                    }
                }
                CParamPassing::InOutPointer => {
                    if param.ty == Some(super::CScalarType::Char) {
                        notes.push(format!("{} non-null inout Unicode scalar", param.name));
                    } else {
                        notes.push(format!("{} non-null inout", param.name));
                    }
                }
                CParamPassing::NullableScalarPtr => {
                    if param.ty == Some(super::CScalarType::Char) {
                        notes.push(format!("{} nullable Unicode scalar", param.name));
                    } else {
                        notes.push(format!("{} nullable", param.name));
                    }
                }
                CParamPassing::NullableScalarInOutPtr => {
                    if param.ty == Some(super::CScalarType::Char) {
                        notes.push(format!(
                            "{} non-null inout nullable Unicode scalar (val/present non-null)",
                            param.name
                        ));
                    } else if param.ty == Some(super::CScalarType::Bool) {
                        notes.push(format!(
                            "{} non-null inout nullable (val/present non-null, bool-normalized)",
                            param.name
                        ));
                    } else {
                        notes.push(format!(
                            "{} non-null inout nullable (val/present non-null)",
                            param.name
                        ));
                    }
                }
                CParamPassing::StringView => {
                    notes.push(format!("{} UTF-8 view (NULL+0 allowed)", param.name));
                }
                CParamPassing::NullableStringView => {
                    notes.push(format!(
                        "{} nullable UTF-8 view (present=false => null; present=true allows NULL+0)",
                        param.name
                    ));
                }
                CParamPassing::InOutStringBuffer => {
                    notes.push(format!(
                        "{} caller-buffered inout UTF-8 string (len non-null, *len<=cap, NULL+0 allowed)",
                        param.name
                    ));
                }
                CParamPassing::ScalarSliceView => {
                    if param.ty == Some(super::CScalarType::Char) {
                        notes.push(format!(
                            "{} aligned Unicode scalar slice (NULL+0 allowed)",
                            param.name
                        ));
                    } else if param.ty == Some(super::CScalarType::Bool) {
                        notes.push(format!(
                            "{} aligned bool slice (NULL+0 allowed; bytes must be 0/1)",
                            param.name
                        ));
                    } else {
                        notes.push(format!("{} aligned slice (NULL+0 allowed)", param.name));
                    }
                }
                CParamPassing::NullableScalarSliceView => {
                    if param.ty == Some(super::CScalarType::Char) {
                        notes.push(format!(
                            "{} nullable aligned Unicode scalar slice (present=false => null; present=true allows NULL+0)",
                            param.name
                        ));
                    } else if param.ty == Some(super::CScalarType::Bool) {
                        notes.push(format!(
                            "{} nullable aligned bool slice (present=false => null; present=true allows NULL+0; bytes must be 0/1)",
                            param.name
                        ));
                    } else {
                        notes.push(format!(
                            "{} nullable aligned slice (present=false => null; present=true allows NULL+0)",
                            param.name
                        ));
                    }
                }
                CParamPassing::PodStructConstPtr(idx) => {
                    let s = &pod_structs[idx];
                    let tag = pod_contract_tag(pod_structs, idx);
                    notes.push(format!("{} non-null const {}*{tag}", param.name, s.name));
                }
                CParamPassing::PodStructInOutPtr(idx) => {
                    let s = &pod_structs[idx];
                    let tag = pod_contract_tag(pod_structs, idx);
                    notes.push(format!("{} non-null inout {}*{tag}", param.name, s.name));
                }
                CParamPassing::NullablePodStructPtr(idx) => {
                    let s = &pod_structs[idx];
                    let tag = pod_contract_tag(pod_structs, idx);
                    notes.push(format!("{} nullable {}*{tag}", param.name, s.name));
                }
                CParamPassing::NullablePodStructInOutPtr(idx) => {
                    let s = &pod_structs[idx];
                    let tag = pod_contract_tag(pod_structs, idx);
                    notes.push(format!(
                        "{} non-null inout nullable {}* (val/present non-null{tag})",
                        param.name, s.name
                    ));
                }
                CParamPassing::PodStructSliceView(idx) => {
                    let s = &pod_structs[idx];
                    let suffix = pod_slice_constraint_suffix(pod_structs, idx);
                    notes.push(format!(
                        "{} aligned {} slice (NULL+0 allowed{suffix})",
                        param.name, s.name
                    ));
                }
                CParamPassing::NullablePodStructSliceView(idx) => {
                    let s = &pod_structs[idx];
                    let suffix = pod_slice_constraint_suffix(pod_structs, idx);
                    notes.push(format!(
                        "{} nullable aligned {} slice (present=false => null; present=true allows NULL+0{suffix})",
                        param.name, s.name
                    ));
                }
                CParamPassing::OpaqueHandlePtr(idx) => {
                    notes.push(format!(
                        "{} non-null const {}*",
                        param.name, opaque_handles[idx].c_typedef
                    ));
                }
                CParamPassing::NullableOpaqueHandlePtr(idx) => {
                    notes.push(format!(
                        "{} nullable const {}*",
                        param.name, opaque_handles[idx].c_typedef
                    ));
                }
                CParamPassing::OpaqueHandleInOutPtr(idx) => {
                    notes.push(format!(
                        "{} non-null inout {}** (*arg non-null)",
                        param.name, opaque_handles[idx].c_typedef
                    ));
                }
                CParamPassing::NullableOpaqueHandleInOutPtr(idx) => {
                    notes.push(format!(
                        "{} non-null inout nullable {}** (*arg may be NULL)",
                        param.name, opaque_handles[idx].c_typedef
                    ));
                }
                CParamPassing::CallbackFn(idx) => {
                    let cb = &callbacks[idx];
                    let mut flags: Vec<String> = Vec::new();
                    let ret_pod_idx = cb.ret_pod_struct.map(|(i, _)| i).or(match cb.ret_nullable {
                        Some((super::CCallbackNullableRet::PodStruct(i), _)) => Some(i),
                        _ => None,
                    });
                    if cb.ret_string.is_some() {
                        if cb.ret_string_nullable {
                            flags.push(
                                "2-stage nullable UTF-8 out buffer, 0=ok/1=buffer_too_small/2=null"
                                    .to_owned(),
                            );
                        } else {
                            flags.push(
                                "2-stage UTF-8 out buffer, 0=ok/1=buffer_too_small".to_owned(),
                            );
                        }
                    } else if cb.ret_pod_struct.is_some() || cb.ret_nullable.is_some() {
                        flags.push("writes non-null out_val".to_owned());
                    }
                    if cb.has_bool_return()
                        || ret_pod_idx.is_some_and(|i| pod_structs[i].has_bool_field(pod_structs))
                    {
                        flags.push("bool-normalized".to_owned());
                    }
                    if cb.needs_unicode_check()
                        || ret_pod_idx.is_some_and(|i| pod_structs[i].has_char_field(pod_structs))
                    {
                        flags.push("Unicode".to_owned());
                    }
                    let mut c_arg_idx = 0usize;
                    for cb_param in &cb.params {
                        match cb_param.kind {
                            super::CCallbackParamKind::OpaqueHandle(h) => {
                                flags.push(format!(
                                    "arg{c_arg_idx} non-null const {}*",
                                    opaque_handles[h].c_typedef
                                ));
                                c_arg_idx += 1;
                            }
                            super::CCallbackParamKind::NullableOpaqueHandle(h) => {
                                flags.push(format!(
                                    "arg{c_arg_idx} nullable const {}*",
                                    opaque_handles[h].c_typedef
                                ));
                                c_arg_idx += 1;
                            }
                            super::CCallbackParamKind::NullableStringView => {
                                flags.push(format!(
                                    "arg{c_arg_idx} nullable UTF-8 view (present=false => null)"
                                ));
                                c_arg_idx += 3;
                            }
                            super::CCallbackParamKind::NullableScalarSliceView(scalar) => {
                                let suffix = match scalar {
                                    super::CScalarType::Char => ", Unicode",
                                    super::CScalarType::Bool => ", bool bytes must be 0/1",
                                    _ => "",
                                };
                                flags.push(format!(
                                    "arg{c_arg_idx} nullable slice view (present=false => null{suffix})"
                                ));
                                c_arg_idx += 3;
                            }
                            super::CCallbackParamKind::NullablePodStructSliceView(idx) => {
                                let suffix = pod_slice_constraint_suffix(pod_structs, idx);
                                flags.push(format!(
                                    "arg{c_arg_idx} nullable {} slice view (present=false => null{suffix})",
                                    pod_structs[idx].name
                                ));
                                c_arg_idx += 3;
                            }
                            super::CCallbackParamKind::StringView
                            | super::CCallbackParamKind::ScalarSliceView(_)
                            | super::CCallbackParamKind::PodStructSliceView(_) => {
                                c_arg_idx += 2;
                            }
                            super::CCallbackParamKind::Scalar(_)
                            | super::CCallbackParamKind::NullableScalar(_)
                            | super::CCallbackParamKind::PodStruct(_)
                            | super::CCallbackParamKind::NullablePodStruct(_) => {
                                c_arg_idx += 1;
                            }
                        }
                    }
                    let extra = if flags.is_empty() {
                        String::new()
                    } else {
                        format!(", {}", flags.join(", "))
                    };
                    notes.push(format!(
                        "{}: non-null synchronous borrowed callback (must not escape{extra})",
                        param.name
                    ));
                }
            }
        }
        if self.has_inout_string() {
            if matches!(self.result, CResultPlan::OpaqueHandleOut { .. }) {
                notes.push(
                    "writes non-null out_val (even on 1=buffer_too_small; caller must release)"
                        .to_owned(),
                );
            } else if matches!(
                self.result,
                CResultPlan::Direct { .. } | CResultPlan::PodStructOut { .. }
            ) {
                notes.push("writes non-null out_val".to_owned());
            }
            if self.result == CResultPlan::StringBuffer {
                notes.push("returns 0=ok/1=buffer_too_small (out_len non-null)".to_owned());
            } else if self.result == CResultPlan::NullableStringBuffer {
                notes.push(
                    "returns 0=ok/1=buffer_too_small/2=null/3=buffer_too_small+null (out_len non-null; untouched on 2/3)"
                        .to_owned(),
                );
            } else if let CResultPlan::NullableOpaqueHandleOut { handle_index } = self.result {
                notes.push(format!(
                    "returns 0=ok/1=buffer_too_small/2=null/3=buffer_too_small+null (writes non-null owned handle to out_val on 0/1; release with {}; untouched on 2/3)",
                    opaque_handles[handle_index].free_symbol
                ));
            } else if matches!(
                self.result,
                CResultPlan::NullableScalarOut { .. } | CResultPlan::NullablePodStructOut { .. }
            ) {
                notes.push(
                    "returns 0=ok/1=buffer_too_small/2=null/3=buffer_too_small+null (writes non-null out_val on 0/1; untouched on 2/3)"
                        .to_owned(),
                );
            } else {
                notes.push("returns 0=ok/1=buffer_too_small".to_owned());
            }
        }
        match self.result {
            CResultPlan::StringBuffer if !self.has_inout_string() => {
                notes.push("returns 0=ok/1=buffer_too_small (out_len non-null)".to_owned());
            }
            CResultPlan::StringBuffer => {}
            CResultPlan::NullableStringBuffer if !self.has_inout_string() => {
                notes.push(
                    "returns 0=ok/1=buffer_too_small/2=null (out_len non-null; untouched on 2)"
                        .to_owned(),
                );
            }
            CResultPlan::NullableStringBuffer => {}
            CResultPlan::NullableScalarOut { .. } | CResultPlan::NullablePodStructOut { .. }
                if !self.has_inout_string() =>
            {
                notes.push("returns true if written to non-null out_val".to_owned());
            }
            CResultPlan::NullableScalarOut { .. } | CResultPlan::NullablePodStructOut { .. } => {}
            CResultPlan::PodStructOut { .. } if !self.has_inout_string() => {
                notes.push("writes non-null out_val".to_owned());
            }
            CResultPlan::OpaqueHandleOut { handle_index } => {
                notes.push(format!(
                    "returns owned handle; release with {}",
                    opaque_handles[handle_index].free_symbol
                ));
            }
            CResultPlan::NullableOpaqueHandleOut { handle_index } if !self.has_inout_string() => {
                notes.push(format!(
                    "returns nullable owned handle; release non-null with {}",
                    opaque_handles[handle_index].free_symbol
                ));
            }
            CResultPlan::NullableOpaqueHandleOut { .. } => {}
            CResultPlan::PodStructOut { .. } | CResultPlan::Void | CResultPlan::Direct { .. } => {}
        }
        if notes.is_empty() {
            None
        } else {
            Some(format!("/* Contract: {} */", notes.join("; ")))
        }
    }

    /// Renders a single C11 prototype declaration, resolving POD struct names from `pod_structs`
    /// and disambiguating parameter names so they never shadow any emitted POD `typedef`.
    #[must_use]
    pub fn render_c_prototype(
        &self,
        pod_structs: &[CPodStructDef],
        opaque_handles: &[COpaqueHandleDef],
        callbacks: &[CCallbackSignature],
    ) -> String {
        let mut typedef_names: BTreeSet<&str> =
            pod_structs.iter().map(|s| s.name.as_str()).collect();
        for h in opaque_handles {
            typedef_names.insert(h.c_typedef.as_str());
        }
        let mut used_names = BTreeSet::new();
        let mut parts: Vec<String> = self
            .parameters
            .iter()
            .map(|param| match param.passing {
                CParamPassing::ByValue => {
                    let name = fresh_c_param_name(&param.name, &typedef_names, &mut used_names);
                    format!("{} {name}", param.ty.expect("scalar param").c_type_name())
                }
                CParamPassing::InOutPointer => {
                    let name = fresh_c_param_name(&param.name, &typedef_names, &mut used_names);
                    format!(
                        "{} *{name}",
                        param.ty.expect("scalar inout param").c_type_name()
                    )
                }
                CParamPassing::NullableScalarPtr => {
                    let name = fresh_c_param_name(&param.name, &typedef_names, &mut used_names);
                    format!(
                        "const {} *{name}",
                        param.ty.expect("nullable scalar param").c_type_name()
                    )
                }
                CParamPassing::NullableScalarInOutPtr => {
                    let (val_name, present_name) =
                        fresh_c_nullable_inout_names(&param.name, &typedef_names, &mut used_names);
                    format!(
                        "{} *{val_name}, bool *{present_name}",
                        param.ty.expect("nullable scalar inout param").c_type_name()
                    )
                }
                CParamPassing::StringView => {
                    let (ptr_name, len_name) =
                        fresh_c_slice_names(&param.name, &typedef_names, &mut used_names);
                    format!("const uint8_t *{ptr_name}, size_t {len_name}")
                }
                CParamPassing::NullableStringView => {
                    let (ptr_name, len_name) =
                        fresh_c_slice_names(&param.name, &typedef_names, &mut used_names);
                    let present_name = fresh_c_param_name(
                        &format!("{}_present", param.name),
                        &typedef_names,
                        &mut used_names,
                    );
                    format!("const uint8_t *{ptr_name}, size_t {len_name}, bool {present_name}")
                }
                CParamPassing::InOutStringBuffer => {
                    let (ptr_name, cap_name, len_name) =
                        fresh_c_inout_string_names(&param.name, &typedef_names, &mut used_names);
                    format!("uint8_t *{ptr_name}, size_t {cap_name}, size_t *{len_name}")
                }
                CParamPassing::ScalarSliceView => {
                    let (ptr_name, len_name) =
                        fresh_c_slice_names(&param.name, &typedef_names, &mut used_names);
                    format!(
                        "const {} *{ptr_name}, size_t {len_name}",
                        param.ty.expect("slice scalar param").c_type_name()
                    )
                }
                CParamPassing::NullableScalarSliceView => {
                    let (ptr_name, len_name) =
                        fresh_c_slice_names(&param.name, &typedef_names, &mut used_names);
                    let present_name = fresh_c_param_name(
                        &format!("{}_present", param.name),
                        &typedef_names,
                        &mut used_names,
                    );
                    format!(
                        "const {} *{ptr_name}, size_t {len_name}, bool {present_name}",
                        param.ty.expect("nullable slice scalar param").c_type_name()
                    )
                }
                CParamPassing::PodStructConstPtr(idx)
                | CParamPassing::NullablePodStructPtr(idx) => {
                    let name = fresh_c_param_name(&param.name, &typedef_names, &mut used_names);
                    format!("const {} *{name}", pod_structs[idx].name)
                }
                CParamPassing::PodStructInOutPtr(idx) => {
                    let name = fresh_c_param_name(&param.name, &typedef_names, &mut used_names);
                    format!("{} *{name}", pod_structs[idx].name)
                }
                CParamPassing::NullablePodStructInOutPtr(idx) => {
                    let (val_name, present_name) =
                        fresh_c_nullable_inout_names(&param.name, &typedef_names, &mut used_names);
                    format!(
                        "{} *{val_name}, bool *{present_name}",
                        pod_structs[idx].name
                    )
                }
                CParamPassing::PodStructSliceView(idx) => {
                    let (ptr_name, len_name) =
                        fresh_c_slice_names(&param.name, &typedef_names, &mut used_names);
                    format!(
                        "const {} *{ptr_name}, size_t {len_name}",
                        pod_structs[idx].name
                    )
                }
                CParamPassing::NullablePodStructSliceView(idx) => {
                    let (ptr_name, len_name) =
                        fresh_c_slice_names(&param.name, &typedef_names, &mut used_names);
                    let present_name = fresh_c_param_name(
                        &format!("{}_present", param.name),
                        &typedef_names,
                        &mut used_names,
                    );
                    format!(
                        "const {} *{ptr_name}, size_t {len_name}, bool {present_name}",
                        pod_structs[idx].name
                    )
                }
                CParamPassing::OpaqueHandlePtr(idx)
                | CParamPassing::NullableOpaqueHandlePtr(idx) => {
                    let name = fresh_c_param_name(&param.name, &typedef_names, &mut used_names);
                    format!("const {} *{name}", opaque_handles[idx].c_typedef)
                }
                CParamPassing::OpaqueHandleInOutPtr(idx)
                | CParamPassing::NullableOpaqueHandleInOutPtr(idx) => {
                    let name = fresh_c_param_name(&param.name, &typedef_names, &mut used_names);
                    format!("{} **{name}", opaque_handles[idx].c_typedef)
                }
                CParamPassing::CallbackFn(idx) => {
                    let fn_name = fresh_c_param_name(
                        &format!("{}_fn", param.name),
                        &typedef_names,
                        &mut used_names,
                    );
                    let data_name = fresh_c_param_name(
                        &format!("{}_data", param.name),
                        &typedef_names,
                        &mut used_names,
                    );
                    format!(
                        "{}, void *{data_name}",
                        callbacks[idx].render_c_fn_ptr_param(&fn_name, pod_structs, opaque_handles)
                    )
                }
            })
            .collect();
        match self.result {
            CResultPlan::StringBuffer | CResultPlan::NullableStringBuffer => {
                let out_ptr = fresh_c_param_name("out_ptr", &typedef_names, &mut used_names);
                let out_cap = fresh_c_param_name("out_cap", &typedef_names, &mut used_names);
                let out_len = fresh_c_param_name("out_len", &typedef_names, &mut used_names);
                parts.push(format!("uint8_t *{out_ptr}"));
                parts.push(format!("size_t {out_cap}"));
                parts.push(format!("size_t *{out_len}"));
            }
            CResultPlan::NullableScalarOut { ty } => {
                let out_val = fresh_c_param_name("out_val", &typedef_names, &mut used_names);
                parts.push(format!("{} *{out_val}", ty.c_type_name()));
            }
            CResultPlan::PodStructOut { struct_index }
            | CResultPlan::NullablePodStructOut { struct_index } => {
                let out_val = fresh_c_param_name("out_val", &typedef_names, &mut used_names);
                parts.push(format!("{} *{out_val}", pod_structs[struct_index].name));
            }
            CResultPlan::Direct { ty, .. } if self.has_inout_string() => {
                let out_val = fresh_c_param_name("out_val", &typedef_names, &mut used_names);
                parts.push(format!("{} *{out_val}", ty.c_type_name()));
            }
            CResultPlan::OpaqueHandleOut { handle_index }
            | CResultPlan::NullableOpaqueHandleOut { handle_index }
                if self.has_inout_string() =>
            {
                let out_val = fresh_c_param_name("out_val", &typedef_names, &mut used_names);
                parts.push(format!(
                    "{} **{out_val}",
                    opaque_handles[handle_index].c_typedef
                ));
            }
            CResultPlan::Void
            | CResultPlan::Direct { .. }
            | CResultPlan::OpaqueHandleOut { .. }
            | CResultPlan::NullableOpaqueHandleOut { .. } => {}
        }
        let params = if parts.is_empty() {
            "void".to_owned()
        } else {
            parts.join(", ")
        };
        let ret_ty = match self.result {
            CResultPlan::OpaqueHandleOut { handle_index }
            | CResultPlan::NullableOpaqueHandleOut { handle_index }
                if !self.has_inout_string() =>
            {
                format!("{} *", opaque_handles[handle_index].c_typedef)
            }
            _ => self.c_return_type_name().to_owned(),
        };
        let sep = if ret_ty.ends_with('*') { "" } else { " " };
        format!("KOVEN_API {ret_ty}{sep}{}({params});", self.export_name)
    }
}

impl CLibraryExportPlan {
    /// Renders a C11/C++ compatible public header matching the validated export table.
    #[must_use]
    pub fn render_c_header(&self, header_guard: &str) -> String {
        let guard = symbols::sanitize_header_guard(header_guard);
        let mut out = String::new();
        out.push_str(&format!("#ifndef {guard}\n#define {guard}\n\n"));
        out.push_str("#include <stdint.h>\n");
        if self.uses_stddef() {
            out.push_str("#include <stddef.h>\n");
        }
        if self.uses_bool() {
            out.push_str("#include <stdbool.h>\n");
        }
        out.push('\n');
        out.push_str("#ifdef __cplusplus\nextern \"C\" {\n#endif\n\n");
        out.push_str("#ifndef KOVEN_API\n");
        out.push_str("  #if defined(__GNUC__) || defined(__clang__)\n");
        out.push_str("    #define KOVEN_API __attribute__((visibility(\"default\")))\n");
        out.push_str("  #else\n");
        out.push_str("    #define KOVEN_API\n");
        out.push_str("  #endif\n");
        out.push_str("#endif\n\n");
        for pod in &self.pod_structs {
            out.push_str("typedef struct {\n");
            for field in &pod.fields {
                let c_ty = match field.ty {
                    CPodFieldType::Scalar(scalar) => scalar.c_type_name(),
                    CPodFieldType::Struct(nested_idx) => self.pod_structs[nested_idx].name.as_str(),
                };
                out.push_str(&format!("    {c_ty} {};\n", field.name));
            }
            let (size, align) = pod.layout(&self.pod_structs);
            out.push_str(&format!("}} {};\n", pod.name));
            out.push_str("#ifdef __cplusplus\n");
            out.push_str(&format!(
                "static_assert(sizeof({}) == {size} && alignof({}) == {align}, \"{} ABI layout mismatch\");\n",
                pod.name, pod.name, pod.name
            ));
            out.push_str("#elif defined(__STDC_VERSION__) && __STDC_VERSION__ >= 201112L\n");
            out.push_str(&format!(
                "_Static_assert(sizeof({}) == {size} && _Alignof({}) == {align}, \"{} ABI layout mismatch\");\n",
                pod.name, pod.name, pod.name
            ));
            out.push_str("#endif\n\n");
        }
        for handle in &self.opaque_handles {
            out.push_str(&format!(
                "typedef struct {} {};\n",
                handle.c_typedef, handle.c_typedef
            ));
            out.push_str(&format!(
                "/* Contract: NULL-safe no-op; releases owned {} handle */\n",
                handle.c_typedef
            ));
            out.push_str(&format!(
                "KOVEN_API void {}({} *handle);\n\n",
                handle.free_symbol, handle.c_typedef
            ));
        }
        for export in &self.exports {
            if let Some(comment) = export.render_c_contract_comment(
                &self.pod_structs,
                &self.opaque_handles,
                &self.callbacks,
            ) {
                out.push_str(&comment);
                out.push('\n');
            }
            out.push_str(&export.render_c_prototype(
                &self.pod_structs,
                &self.opaque_handles,
                &self.callbacks,
            ));
            out.push('\n');
        }
        out.push_str("\n#ifdef __cplusplus\n}\n#endif\n\n");
        out.push_str(&format!("#endif /* {guard} */\n"));
        out
    }

    /// Renders a Linux ELF linker `--version-script` restricting dynamic exports to the whitelist.
    #[must_use]
    pub fn render_elf_version_script(&self, version_tag: &str) -> String {
        let mut out = String::new();
        out.push_str(&format!("{version_tag} {{\n    global:\n"));
        for handle in &self.opaque_handles {
            out.push_str(&format!("        {};\n", handle.free_symbol));
        }
        for export in &self.exports {
            out.push_str(&format!("        {};\n", export.export_name));
        }
        out.push_str("    local:\n        *;\n};\n");
        out
    }

    /// Renders a macOS Mach-O `-exported_symbols_list` restricting dynamic exports to the whitelist.
    #[must_use]
    pub fn render_macho_exported_symbols_list(&self) -> String {
        let mut out = String::new();
        for handle in &self.opaque_handles {
            out.push_str(&format!("_{}\n", handle.free_symbol));
        }
        for export in &self.exports {
            out.push_str(&format!("_{}\n", export.export_name));
        }
        out
    }
}
