//! 宿主显式授予 N1a 标准来源能力；不从源码文本或路径推断。
use super::{
    TypeCheckingError, TypeEnvironment,
    source_authority_kernel::{decide_source_grant, is_source_authorized},
};
use crate::source::{SourceId, SourceMap};

/// 宿主实际加载的标准源身份；只有对应源可调用其专属原语
/// （stdout/stderr 写入见 SPEC-0842、SPEC-0878，浮点数学见 SPEC-0879，文件读写见 SPEC-0926）。
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct PrimitiveSources {
    pub(super) stdout: Option<SourceId>,
    pub(super) stderr: Option<SourceId>,
    pub(super) math: Option<SourceId>,
    pub(super) concurrent: Option<SourceId>,
    pub(super) file: Option<SourceId>,
    pub(super) net: Option<SourceId>,
    /// SPEC-0969：`koven/system/system.ko`，只有它可调用进程退出原语。
    pub(super) system: Option<SourceId>,
    /// L6b：`koven/time/time.ko`，只有它可调用单调时钟、墙钟与 sleep 原语。
    pub(super) time: Option<SourceId>,
    /// SPEC-1590：`koven/math/big.ko`；不授予任何原语，只限定 `BigInt`、`BigDecimal` 的构造来源。
    pub(super) big_number: Option<SourceId>,
    /// SPEC-1594：`koven/system/environment.ko`，只有它可调用环境变量原语。
    pub(super) environment: Option<SourceId>,
}

impl TypeEnvironment {
    /// Existing explicit host grants only. This does not classify paths or
    /// authorize a new source. The CF-X03 source gate combines these exact IDs
    /// with the validated builtin Result/Display/Pair declarations.
    pub(crate) fn registered_standard_source_grants(&self) -> impl Iterator<Item = SourceId> + '_ {
        let primitive = self.primitive_sources;
        self.text_sources
            .iter()
            .copied()
            .chain(self.range_sources.iter().copied())
            .chain(self.range_extension_sources.iter().copied())
            .chain(
                [
                    primitive.stdout,
                    primitive.stderr,
                    primitive.math,
                    primitive.concurrent,
                    primitive.file,
                    primitive.net,
                    primitive.system,
                    primitive.time,
                    primitive.big_number,
                    primitive.environment,
                ]
                .into_iter()
                .flatten(),
            )
    }

    /// Authorize only the actual host-loaded text source; package and path grant no access.
    pub fn authorize_text_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), TypeCheckingError> {
        sources.source_text(source)?;
        let decision = decide_source_grant(is_source_authorized(&self.text_sources, &source));
        if decision.should_insert {
            self.text_sources.push(source);
        }
        if decision.should_advance_snapshot {
            self.advance_snapshot();
        }
        Ok(())
    }

    /// 查询实际 SourceId 的文本能力，不从路径或包名推断。
    pub fn is_authorized_text_source(&self, source: SourceId) -> bool {
        is_source_authorized(&self.text_sources, &source)
    }

    /// Authorize synchronous stdout writes for the exact host-loaded source.
    pub fn authorize_stdout_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), TypeCheckingError> {
        sources.source_text(source)?;
        if self.primitive_sources.stdout != Some(source) {
            self.primitive_sources.stdout = Some(source);
            self.advance_snapshot();
        }
        Ok(())
    }

    /// SPEC-0878: authorize synchronous stderr writes for the exact host-loaded source.
    pub fn authorize_stderr_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), TypeCheckingError> {
        sources.source_text(source)?;
        if self.primitive_sources.stderr != Some(source) {
            self.primitive_sources.stderr = Some(source);
            self.advance_snapshot();
        }
        Ok(())
    }

    /// SPEC-0926：只为宿主实际加载的 `koven/io/file.ko` 授权文件原语。
    pub fn authorize_file_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), TypeCheckingError> {
        sources.source_text(source)?;
        if self.primitive_sources.file != Some(source) {
            self.primitive_sources.file = Some(source);
            self.advance_snapshot();
        }
        Ok(())
    }

    /// 查询实际 SourceId 是否为授权的 `koven/io/file.ko`。
    pub fn is_authorized_file_source(&self, source: SourceId) -> bool {
        self.primitive_sources.file == Some(source)
    }

    /// SPEC-0879: authorize the floating math primitives for the exact host-loaded source.
    pub fn authorize_math_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), TypeCheckingError> {
        sources.source_text(source)?;
        if self.primitive_sources.math != Some(source) {
            self.primitive_sources.math = Some(source);
            self.advance_snapshot();
        }
        Ok(())
    }

    /// SPEC-0915：授权 `koven.concurrent` 标准源；其 `thread` 声明的 body 形参获得跨线程 effect，
    /// 且只有该源可调用线程 spawn 原语。
    pub fn authorize_concurrent_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), TypeCheckingError> {
        sources.source_text(source)?;
        if self.primitive_sources.concurrent != Some(source) {
            self.primitive_sources.concurrent = Some(source);
            self.advance_snapshot();
        }
        Ok(())
    }

    /// SPEC-0927：授权实际的 `koven/net/net.ko`；只有该源可调用 socket 原语。
    pub fn authorize_net_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), TypeCheckingError> {
        sources.source_text(source)?;
        if self.primitive_sources.net != Some(source) {
            self.primitive_sources.net = Some(source);
            self.advance_snapshot();
        }
        Ok(())
    }

    /// SPEC-0969：授权实际的 `koven/system/system.ko`；只有该源可调用 `processExit`。
    pub fn authorize_system_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), TypeCheckingError> {
        sources.source_text(source)?;
        if self.primitive_sources.system != Some(source) {
            self.primitive_sources.system = Some(source);
            self.advance_snapshot();
        }
        Ok(())
    }

    /// SPEC-1594：授权实际的 `koven/system/environment.ko`；只有该源可调用环境变量原语。
    pub fn authorize_environment_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), TypeCheckingError> {
        sources.source_text(source)?;
        if self.primitive_sources.environment != Some(source) {
            self.primitive_sources.environment = Some(source);
            self.advance_snapshot();
        }
        Ok(())
    }

    /// SPEC-1594：查询实际 SourceId 是否为授权的 `koven/system/environment.ko`。
    pub fn is_authorized_environment_source(&self, source: SourceId) -> bool {
        self.primitive_sources.environment == Some(source)
    }

    /// 查询实际 SourceId 是否为授权的 `koven/system/system.ko`。
    pub fn is_authorized_system_source(&self, source: SourceId) -> bool {
        self.primitive_sources.system == Some(source)
    }

    /// L6b：授权实际的 `koven/time/time.ko`；只有该源可调用时间原语。
    pub fn authorize_time_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), TypeCheckingError> {
        sources.source_text(source)?;
        if self.primitive_sources.time != Some(source) {
            self.primitive_sources.time = Some(source);
            self.advance_snapshot();
        }
        Ok(())
    }

    /// 查询实际 SourceId 是否为授权的 `koven/time/time.ko`。
    pub fn is_authorized_time_source(&self, source: SourceId) -> bool {
        self.primitive_sources.time == Some(source)
    }

    /// SPEC-1590：授权实际的 `koven/math/big.ko`；只决定谁能构造 `BigInt`、`BigDecimal`，不授予原语。
    pub fn authorize_big_number_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), TypeCheckingError> {
        sources.source_text(source)?;
        if self.primitive_sources.big_number != Some(source) {
            self.primitive_sources.big_number = Some(source);
            self.advance_snapshot();
        }
        Ok(())
    }

    /// 查询实际 SourceId 是否为授权的 `koven/math/big.ko`。
    pub fn is_authorized_big_number_source(&self, source: SourceId) -> bool {
        self.primitive_sources.big_number == Some(source)
    }

    /// 查询实际 SourceId 是否为授权的 `koven/net/net.ko`。
    pub fn is_authorized_net_source(&self, source: SourceId) -> bool {
        self.primitive_sources.net == Some(source)
    }

    /// 查询实际 SourceId 是否为授权的 `koven.concurrent` 源。
    pub fn is_authorized_concurrent_source(&self, source: SourceId) -> bool {
        self.primitive_sources.concurrent == Some(source)
    }

    /// 单独授权宿主加载的标准来源登记受限 Borrow List/View 扩展签名。
    /// 不授予 producer/构造权限，也不代表实际来源或后端交付已证明。
    pub fn authorize_range_extension_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), TypeCheckingError> {
        sources.source_text(source)?;
        let decision =
            decide_source_grant(is_source_authorized(&self.range_extension_sources, &source));
        if decision.should_insert {
            self.range_extension_sources.push(source);
        }
        if decision.should_advance_snapshot {
            self.advance_snapshot();
        }
        Ok(())
    }

    /// 查询独立扩展权限；既有 producer 权限不会隐式升级。
    pub fn is_authorized_range_extension_source(&self, source: SourceId) -> bool {
        is_source_authorized(&self.range_extension_sources, &source)
    }

    /// SPEC-0966：可信扩展声明的来源身份。复用宿主已授予的文本或范围扩展身份，
    /// 不新增第二套授权；package、源码名或路径不能冒充。
    pub fn is_trusted_extension_source(&self, source: SourceId) -> bool {
        self.is_authorized_text_source(source) || self.is_authorized_range_extension_source(source)
    }

    /// 授权已加载的标准来源使用受限 N1a producer/构造原语。
    /// SourceId 包含 SourceMap 身份；同名文件和其他 map 的同下标不能冒充。
    pub fn authorize_range_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), TypeCheckingError> {
        sources.source_text(source)?;
        let decision = decide_source_grant(is_source_authorized(&self.range_sources, &source));
        if decision.should_insert {
            self.range_sources.push(source);
        }
        if decision.should_advance_snapshot {
            self.advance_snapshot();
        }
        Ok(())
    }

    /// 查询宿主授权；源码不能构造或扩大该能力。
    pub fn is_authorized_range_source(&self, source: SourceId) -> bool {
        is_source_authorized(&self.range_sources, &source)
    }
}
