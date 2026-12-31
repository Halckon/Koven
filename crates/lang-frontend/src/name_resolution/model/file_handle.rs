//! SPEC-1593：`koven.io` 的文件描述符释放凭据 `FileHandle`。与 `NetHandle` 同为源私有类型：
//! 不进入全局查找，也不经授权源所在 package 的 import 导出，只在授权的 file 源内按名解析。
//! 打开、收为凭据、写入与关闭原语沿用 file 原语的登记与授权（只在授权 file 源内可调用）。
use super::{ExternalSymbolId, ExternalSymbolKind, NameEnvironment, Namespace};
use crate::source::{SourceError, SourceId, SourceMap};

impl NameEnvironment {
    /// 登记凭据类型；调用方必须把它追加在既有标准符号之后。
    pub(crate) fn register_file_handle_name(&mut self) -> ExternalSymbolId {
        let handle = self.register_hidden("FileHandle", ExternalSymbolKind::Type);
        self.file_handle = Some(handle);
        handle
    }

    /// 授权宿主加载的实际 `koven/io/file.ko`；包名相同的用户源不获得授权。
    pub fn authorize_file_handle_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), SourceError> {
        sources.source_text(source)?;
        self.file_handle_source = Some(source);
        Ok(())
    }

    /// 只在授权源内按名解析凭据类型。
    pub(in crate::name_resolution) fn file_handle_symbol(
        &self,
        source: SourceId,
        namespace: Namespace,
        name: &str,
    ) -> Option<ExternalSymbolId> {
        if self.file_handle_source != Some(source)
            || namespace != Namespace::Type
            || name != "FileHandle"
        {
            return None;
        }
        self.file_handle
    }
}
