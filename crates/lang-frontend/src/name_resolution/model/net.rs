//! SPEC-0927：`koven.net` 的 release token 与 socket 原语名。全部是源私有符号：
//! 不进入全局查找，也不经授权源所在 package 的 import 导出，只在授权源内按名解析。
//! SPEC-0992（NET2）追加 UDP 的 `netUdpOpen`、`netSendTo`、`netReceiveFrom`。
//! SPEC-1031（NET3）追加区间读写 `netWriteRange`、`netReadRange`、`netSendToRange` 与已连接 UDP 的
//! `netUdpConnect`、`netSend`；SPEC-1032（NET3）追加主机名解析的 `netResolve`。
//! SPEC-1034（NET3 超时运行时，公开接口未启用）追加 `netDeadline` 与带绝对截止时间的
//! `netTcpConnectTimed`、`netAcceptTimed`、`netReadTimed`、`netWriteTimed`、`netReceiveFromTimed`。
//! SPEC-1044（NET3 其余超时）追加 UDP 发送的 `netSendToTimed` 与 `netSendTimed`。
//! SPEC-1045（NET3 解析超时）追加带时限解析的 `netResolveTimed`。
use super::{ExternalSymbolId, ExternalSymbolKind, NameEnvironment, Namespace};
use crate::source::{SourceError, SourceId, SourceMap};

/// 由标准环境绑定到 `NetHandle` 内建类型与 socket 原语的编译器符号。
#[derive(Clone, Copy, Debug)]
pub(crate) struct NetSymbols {
    pub(crate) handle: ExternalSymbolId,
    pub(crate) tcp_open: ExternalSymbolId,
    pub(crate) adopt: ExternalSymbolId,
    pub(crate) local_addr: ExternalSymbolId,
    pub(crate) close: ExternalSymbolId,
    pub(crate) tcp_connect: ExternalSymbolId,
    pub(crate) accept: ExternalSymbolId,
    pub(crate) read: ExternalSymbolId,
    pub(crate) write: ExternalSymbolId,
    pub(crate) shutdown_write: ExternalSymbolId,
    pub(crate) peer_addr: ExternalSymbolId,
    pub(crate) udp_open: ExternalSymbolId,
    pub(crate) send_to: ExternalSymbolId,
    pub(crate) receive_from: ExternalSymbolId,
    pub(crate) write_range: ExternalSymbolId,
    pub(crate) read_range: ExternalSymbolId,
    pub(crate) send_to_range: ExternalSymbolId,
    pub(crate) udp_connect: ExternalSymbolId,
    pub(crate) send: ExternalSymbolId,
    pub(crate) resolve: ExternalSymbolId,
    pub(crate) deadline: ExternalSymbolId,
    pub(crate) tcp_connect_timed: ExternalSymbolId,
    pub(crate) accept_timed: ExternalSymbolId,
    pub(crate) read_timed: ExternalSymbolId,
    pub(crate) write_timed: ExternalSymbolId,
    pub(crate) receive_from_timed: ExternalSymbolId,
    pub(crate) send_to_timed: ExternalSymbolId,
    pub(crate) send_timed: ExternalSymbolId,
    pub(crate) resolve_timed: ExternalSymbolId,
}

impl NameEnvironment {
    /// 登记 token 类型与原语；调用方必须把它们追加在既有标准符号之后。
    pub(crate) fn register_net_names(&mut self) -> NetSymbols {
        let handle = self.register_hidden("NetHandle", ExternalSymbolKind::Type);
        let symbols = NetSymbols {
            handle,
            tcp_open: self.register_hidden("netTcpOpen", ExternalSymbolKind::Function),
            adopt: self.register_hidden("netAdopt", ExternalSymbolKind::Function),
            local_addr: self.register_hidden("netLocalAddr", ExternalSymbolKind::Function),
            close: self.register_hidden("netClose", ExternalSymbolKind::Function),
            tcp_connect: self.register_hidden("netTcpConnect", ExternalSymbolKind::Function),
            accept: self.register_hidden("netAccept", ExternalSymbolKind::Function),
            read: self.register_hidden("netRead", ExternalSymbolKind::Function),
            write: self.register_hidden("netWrite", ExternalSymbolKind::Function),
            shutdown_write: self.register_hidden("netShutdownWrite", ExternalSymbolKind::Function),
            peer_addr: self.register_hidden("netPeerAddr", ExternalSymbolKind::Function),
            udp_open: self.register_hidden("netUdpOpen", ExternalSymbolKind::Function),
            send_to: self.register_hidden("netSendTo", ExternalSymbolKind::Function),
            receive_from: self.register_hidden("netReceiveFrom", ExternalSymbolKind::Function),
            write_range: self.register_hidden("netWriteRange", ExternalSymbolKind::Function),
            read_range: self.register_hidden("netReadRange", ExternalSymbolKind::Function),
            send_to_range: self.register_hidden("netSendToRange", ExternalSymbolKind::Function),
            udp_connect: self.register_hidden("netUdpConnect", ExternalSymbolKind::Function),
            send: self.register_hidden("netSend", ExternalSymbolKind::Function),
            resolve: self.register_hidden("netResolve", ExternalSymbolKind::Function),
            deadline: self.register_hidden("netDeadline", ExternalSymbolKind::Function),
            tcp_connect_timed: self
                .register_hidden("netTcpConnectTimed", ExternalSymbolKind::Function),
            accept_timed: self.register_hidden("netAcceptTimed", ExternalSymbolKind::Function),
            read_timed: self.register_hidden("netReadTimed", ExternalSymbolKind::Function),
            write_timed: self.register_hidden("netWriteTimed", ExternalSymbolKind::Function),
            receive_from_timed: self
                .register_hidden("netReceiveFromTimed", ExternalSymbolKind::Function),
            send_to_timed: self.register_hidden("netSendToTimed", ExternalSymbolKind::Function),
            send_timed: self.register_hidden("netSendTimed", ExternalSymbolKind::Function),
            resolve_timed: self.register_hidden("netResolveTimed", ExternalSymbolKind::Function),
        };
        self.net_private.extend([
            symbols.handle,
            symbols.tcp_open,
            symbols.adopt,
            symbols.local_addr,
            symbols.close,
            symbols.tcp_connect,
            symbols.accept,
            symbols.read,
            symbols.write,
            symbols.shutdown_write,
            symbols.peer_addr,
            symbols.udp_open,
            symbols.send_to,
            symbols.receive_from,
            symbols.write_range,
            symbols.read_range,
            symbols.send_to_range,
            symbols.udp_connect,
            symbols.send,
            symbols.resolve,
            symbols.deadline,
            symbols.tcp_connect_timed,
            symbols.accept_timed,
            symbols.read_timed,
            symbols.write_timed,
            symbols.receive_from_timed,
            symbols.send_to_timed,
            symbols.send_timed,
            symbols.resolve_timed,
        ]);
        symbols
    }

    /// 授权宿主加载的实际 `koven/net/net.ko`；包名相同的用户源不获得授权。
    pub fn authorize_net_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), SourceError> {
        sources.source_text(source)?;
        self.net_source = Some(source);
        Ok(())
    }

    /// 只在授权源内按名与命名空间解析 token 类型或原语。
    pub(in crate::name_resolution) fn net_private_symbol(
        &self,
        source: SourceId,
        namespace: Namespace,
        name: &str,
    ) -> Option<ExternalSymbolId> {
        if self.net_source != Some(source) {
            return None;
        }
        self.net_private.iter().copied().find(|id| {
            self.symbol(*id).is_some_and(|symbol| {
                symbol.name() == name
                    && match symbol.kind() {
                        ExternalSymbolKind::Type => namespace == Namespace::Type,
                        ExternalSymbolKind::Function | ExternalSymbolKind::Value => {
                            namespace == Namespace::Value
                        }
                    }
            })
        })
    }
}
