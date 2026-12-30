//! Public C11/C++17 header and linker symbol-script rendering for `CLibraryExportPlan`.

use super::{CFnAbiPlan, CLibraryExportPlan, CParamPassing, CResultPlan, symbols};

impl CFnAbiPlan {
    /// Renders a single C11 prototype declaration for this function.
    #[must_use]
    pub fn render_c_prototype(&self) -> String {
        let mut parts: Vec<String> = self
            .parameters
            .iter()
            .map(|param| match param.passing {
                CParamPassing::ByValue => format!(
                    "{} {}",
                    param.ty.expect("scalar param").c_type_name(),
                    param.name
                ),
                CParamPassing::InOutPointer => format!(
                    "{} *{}",
                    param.ty.expect("scalar inout param").c_type_name(),
                    param.name
                ),
                CParamPassing::NullableScalarPtr => format!(
                    "const {} *{}",
                    param.ty.expect("nullable scalar param").c_type_name(),
                    param.name
                ),
                CParamPassing::StringView => {
                    format!("const uint8_t *{0}_ptr, size_t {0}_len", param.name)
                }
                CParamPassing::ScalarSliceView => format!(
                    "const {} *{1}_ptr, size_t {1}_len",
                    param.ty.expect("slice scalar param").c_type_name(),
                    param.name
                ),
            })
            .collect();
        match self.result {
            CResultPlan::StringBuffer => {
                parts.push("uint8_t *out_ptr".to_owned());
                parts.push("size_t out_cap".to_owned());
                parts.push("size_t *out_len".to_owned());
            }
            CResultPlan::NullableScalarOut { ty } => {
                parts.push(format!("{} *out_val", ty.c_type_name()));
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
        for export in &self.exports {
            out.push_str(&export.render_c_prototype());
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
