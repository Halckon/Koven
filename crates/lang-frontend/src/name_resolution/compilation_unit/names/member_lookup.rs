//! Guide 05 扩展查找：按成员名收集全部可见扩展声明；receiver 类型筛选由类型阶段完成。
//!
//! 这不是普通值名称查询：同名 local、参数与非扩展顶层声明不参与也不遮蔽，多个 wildcard 来源
//! 在此不判歧义，因为名称阶段不知道 receiver 类型。
use super::*;
use crate::parser::Item;

impl UnitResolver<'_> {
    pub(super) fn collect_extension_lookups(&mut self) -> Result<(), CompilationUnitNameError> {
        for source_index in 0..self.local.len() {
            let source = SourceUnitId(source_index);
            let file = &self.bindings[source_index];
            for hint in self.local[source_index].value_lookup_hints() {
                let name = self
                    .sources
                    .slice(hint.span())
                    .map_err(NameResolutionError::from)?;
                let key = (namespace_rank(Namespace::Value), name.to_owned());
                // 当前文件/同 package 声明与 exact import 同为文件级显式绑定（同名即 L0150）。
                let mut explicit = Vec::new();
                for binding in [file.automatic.get(&key), file.exact.get(&key)]
                    .into_iter()
                    .flatten()
                {
                    self.append_extensions(binding, &mut explicit)?;
                }
                let mut wildcard = Vec::new();
                for package in &file.wildcards {
                    if let Some(binding) = self.declarations.get(&(*package, key.0, key.1.clone()))
                    {
                        self.append_extensions(
                            &self.visible_binding(binding, source),
                            &mut wildcard,
                        )?;
                    }
                }
                if !explicit.is_empty() || !wildcard.is_empty() {
                    self.extension_lookups.push(UnitExtensionLookup::new(
                        source,
                        hint.span(),
                        explicit,
                        wildcard,
                    ));
                }
            }
        }
        Ok(())
    }

    fn append_extensions(
        &self,
        binding: &DeclarationBinding,
        extensions: &mut Vec<DeclarationId>,
    ) -> Result<(), CompilationUnitNameError> {
        for &id in &binding.0 {
            if self.is_extension(id)? {
                extensions.push(id);
            }
        }
        Ok(())
    }

    /// 只看声明语法是否带显式 receiver；来源授权仍由类型阶段的签名绑定裁定。
    fn is_extension(&self, id: DeclarationId) -> Result<bool, CompilationUnitNameError> {
        let declaration = &self.index.declarations()[id.index()];
        let items = self.inputs[declaration.source_unit().index()].ast().items();
        let mut root = declaration.root();
        loop {
            match items
                .get(root)
                .map_err(NameResolutionError::from)?
                .payload()
            {
                Item::Modified { declaration, .. } => root = *declaration,
                Item::Function {
                    extension_receiver, ..
                } => return Ok(extension_receiver.is_some()),
                _ => return Ok(false),
            }
        }
    }
}
