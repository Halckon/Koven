//! Public C11/C++17 header and linker symbol-script rendering for `CLibraryExportPlan`.

use std::collections::BTreeSet;

use super::{
    CFnAbiPlan, CLibraryExportPlan, CParamPassing, CPodFieldType, CPodStructDef, CResultPlan,
    symbols,
};

fn fresh_c_param_name(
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

impl CFnAbiPlan {
    /// Renders a single C11 prototype declaration, resolving POD struct names from `pod_structs`
    /// and disambiguating parameter names so they never shadow any emitted POD `typedef`.
    #[must_use]
    pub fn render_c_prototype(&self, pod_structs: &[CPodStructDef]) -> String {
        let typedef_names: BTreeSet<&str> = pod_structs.iter().map(|s| s.name.as_str()).collect();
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
                CParamPassing::StringView => {
                    let (ptr_name, len_name) =
                        fresh_c_slice_names(&param.name, &typedef_names, &mut used_names);
                    format!("const uint8_t *{ptr_name}, size_t {len_name}")
                }
                CParamPassing::ScalarSliceView => {
                    let (ptr_name, len_name) =
                        fresh_c_slice_names(&param.name, &typedef_names, &mut used_names);
                    format!(
                        "const {} *{ptr_name}, size_t {len_name}",
                        param.ty.expect("slice scalar param").c_type_name()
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
                CParamPassing::PodStructSliceView(idx) => {
                    let (ptr_name, len_name) =
                        fresh_c_slice_names(&param.name, &typedef_names, &mut used_names);
                    format!(
                        "const {} *{ptr_name}, size_t {len_name}",
                        pod_structs[idx].name
                    )
                }
            })
            .collect();
        match self.result {
            CResultPlan::StringBuffer => {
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
            CResultPlan::Void | CResultPlan::Direct { .. } => {}
        }
        let params = if parts.is_empty() {
            "void".to_owned()
        } else {
            parts.join(", ")
        };
        format!(
            "KOVEN_API {} {}({});",
            self.result.c_type_name(),
            self.export_name,
            params
        )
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
        for export in &self.exports {
            out.push_str(&export.render_c_prototype(&self.pod_structs));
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
        for export in &self.exports {
            out.push_str(&format!("_{}\n", export.export_name));
        }
        out
    }
}
