//! 封闭 owning callable 包装体的两种形态。
use super::ValueId;

/// Only the verifier-sealed nested worker can construct this one-field wrapper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScopedOwningBody {
    Empty { callable: ValueId },
    Capture { inner: ValueId },
}

impl ScopedOwningBody {
    /// 两种形态都只消费一个值。
    pub(super) const fn payload(self) -> ValueId {
        match self {
            Self::Empty { callable: payload } | Self::Capture { inner: payload } => payload,
        }
    }
}
