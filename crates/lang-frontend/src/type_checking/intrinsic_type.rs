//! 编译器拥有的内建类型构造器身份（Box/Rc/顺序容器/Map/View/Thread/NetHandle/FileHandle）。

/// 由类型环境显式绑定、不能由源码同名声明冒充的内建类型构造器。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IntrinsicTypeConstructor {
    /// Exclusive heap owner for one concrete value-class instance.
    Box,
    /// Reference-counted shared owner; runtime API remains a Phase 5 concern.
    Rc,
    /// Fixed-length mutable-element sequential owner.
    Array,
    /// Read-only sequential owner.
    List,
    /// Growable sequential owner.
    MutableList,
    /// Read-only associative key-value owner.
    Map,
    /// Growable associative key-value owner.
    MutableMap,
    /// Single-source, non-escaping inline range descriptor; owns no elements.
    View,
    /// SPEC-0915：`koven.concurrent` 导出的线程句柄；MoveOnly 资源，析构时隐式 join。
    Thread,
    /// SPEC-0917：channel 发送端 `Sender<T>`。
    Sender,
    /// SPEC-0917：channel 接收端 `Receiver<T>`。
    Receiver,
    /// SPEC-0927：`koven.net` 的描述符释放凭据；MoveOnly 资源，只在授权 net 源内可命名，
    /// 析构时尽力关闭并丢弃结果。
    NetHandle,
    /// SPEC-1593：`koven.io` 的文件描述符释放凭据（`FileSink`）；MoveOnly 资源，只在授权 file 源内
    /// 可命名，析构时尽力关闭并丢弃结果。与 `NetHandle` 互不通用。
    FileHandle,
}

impl IntrinsicTypeConstructor {
    /// 期望的泛型类型实参数量。
    #[must_use]
    pub const fn expected_type_argument_count(self) -> usize {
        match self {
            Self::Box
            | Self::Rc
            | Self::Array
            | Self::List
            | Self::MutableList
            | Self::View
            | Self::Thread
            | Self::Sender
            | Self::Receiver => 1,
            Self::Map | Self::MutableMap => 2,
            Self::NetHandle | Self::FileHandle => 0,
        }
    }
}
