//! SPEC-0966（Guide v0.85）：可信扩展声明的统一签名绑定。
//!
//! 准入只看来源授权、receiver 类型集合、`borrow` receiver 与 owned 结果，不按函数名登记；
//! 绑定只证明“可作为扩展调用”，不是根来源或可执行交付证明。
use crate::source::{SourceId, Span};

/// 同一 typed 产物内的 canonical callable 与其声明的 receiver 类型模板。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrustedExtensionBinding<C, T> {
    source: SourceId,
    callable: C,
    receiver_type: T,
    receiver_span: Span,
}

impl<C: Copy, T: Copy> TrustedExtensionBinding<C, T> {
    /// 调用方已核对 receiver 类型集合、mode 与结果合同；这里只核对授权与 span 来源一致。
    pub(crate) fn bind(
        authorized: bool,
        source: SourceId,
        callable: C,
        receiver_type: T,
        receiver_span: Span,
    ) -> Option<Self> {
        // 复用 F6 共享内核的短路授权门：未授权时绝不检查 receiver span 来源。
        super::extension_binding_kernel::can_bind_text_extension_by(authorized, || {
            receiver_span.source_id() == source
        })
        .then_some(Self {
            source,
            callable,
            receiver_type,
            receiver_span,
        })
    }

    /// 返回授权时的实际源码身份。
    #[must_use]
    pub const fn source(self) -> SourceId {
        self.source
    }

    /// 返回同一分析中的 canonical callable。
    #[must_use]
    pub const fn callable(self) -> C {
        self.callable
    }

    /// 返回声明的 receiver 类型（集合元素位置可含扩展自身的类型参数）。
    #[must_use]
    pub const fn receiver_type(self) -> T {
        self.receiver_type
    }

    /// 可信扩展 receiver 一律以 Borrow 交付。
    #[must_use]
    pub const fn receiver_mode(self) -> super::ParameterMode {
        super::ParameterMode::Borrow
    }

    /// 返回 receiver 类型的可追溯源码区间。
    #[must_use]
    pub const fn receiver_span(self) -> Span {
        self.receiver_span
    }
}
