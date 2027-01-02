use std::collections::BTreeSet;

use crate::name_resolution::NameEnvironment;

use super::{
    BuiltinType, Capability, EnvironmentFunction, EnvironmentFunctionEffect, EnvironmentParameter,
    EnvironmentType, ExternalTypeBinding, IntrinsicCallable, IntrinsicTypeConstructor,
    ParameterMode, TypeCheckingError, TypeEnvironment, standard_environments,
};

#[test]
fn standard_environments_declare_all_compiler_bound_identities_once() {
    let (first_names, first_types) = standard_environments();
    let (second_names, _second_types) = standard_environments();
    let mut expected = BuiltinType::ALL
        .map(BuiltinType::name)
        .into_iter()
        .collect::<Vec<_>>();
    expected.extend([
        "Copyable",
        "Transferable",
        "Hashable",
        "Box",
        "Rc",
        "Array",
        "List",
        "MutableList",
        "Map",
        "MutableMap",
        "View",
        "error",
        "println",
        "arrayOf",
        "listOf",
        "mutableListOf",
        "mapOf",
        "mutableMapOf",
        "replace",
        "swap",
        "rangeView",
        "textByteLength",
        "textByteAt",
        "textUtf8ErrorOffset",
        "textCopyBytes",
        "textCopySlice",
        "mathDoubleAbs",
        "mathDoubleSqrt",
        "mathDoubleFloor",
        "mathDoubleCeil",
        "mathDoubleRound",
        "mathDoubleMin",
        "mathDoubleMax",
        "mathFloatAbs",
        "mathFloatSqrt",
        "mathFloatFloor",
        "mathFloatCeil",
        "mathFloatRound",
        "mathFloatMin",
        "mathFloatMax",
        "stdOutputWrite",
        "stdErrorWrite",
        "Equatable",
        "Comparable",
        "Thread",
        "concurrentThreadSpawn",
        "Sender",
        "Receiver",
        "concurrentChannelOpen",
        "Sender.send",
        "Sender.clone",
        "Receiver.receive",
        "fileLoad",
        "fileLoadedSize",
        "fileLoadedByte",
        "fileRelease",
        "fileWrite",
        "NetHandle",
        "netTcpOpen",
        "netAdopt",
        "netLocalAddr",
        "netClose",
        "netTcpConnect",
        "netAccept",
        "netRead",
        "netWrite",
        "netShutdownWrite",
        "netPeerAddr",
        "netUdpOpen",
        "netSendTo",
        "netReceiveFrom",
        "netWriteRange",
        "netReadRange",
        "netSendToRange",
        "netUdpConnect",
        "netSend",
        "netResolve",
        "netDeadline",
        "netTcpConnectTimed",
        "netAcceptTimed",
        "netReadTimed",
        "netWriteTimed",
        "netReceiveFromTimed",
        "netSendToTimed",
        "netSendTimed",
        "netResolveTimed",
        "stdinReadLine",
        "directoryLoad",
        "processExit",
        "mathDoublePow",
        "mathFloatPow",
        "timeMonotonicNanos",
        "timeWallNanos",
        "timeSleepNanos",
        "stdOutputWriteBytes",
        "stdErrorWriteBytes",
        "fileWriteAt",
        "fileSync",
        "directorySync",
        // SPEC-1593：文件输出流的释放凭据与四个原语。
        "FileHandle",
        "fileSinkOpen",
        "fileAdopt",
        "fileSinkWrite",
        "fileClose",
        // SPEC-1594：读流、标准流原始字节与宿主信息的六个原语。
        "fileSourceOpen",
        "fileReadLink",
        "fileSourceRead",
        "stdinReadBytes",
        "streamInfo",
        "streamIsTerminal",
        "streamTerminalSize",
        "streamRawEnter",
        "streamRawRestore",
        "environmentRead",
        // SPEC-1595：元数据与目录创建的三个原语。
        "fileMetadata",
        "fileHandleMetadata",
        "directoryCreate",
        // SPEC-1597：标准流可读就绪等待。
        "streamWaitReadable",
        // SPEC-1600：进程调用名与当前工作目录原语。
        "processInvocationName",
        "processCurrentDirectory",
        // STD-B2：同句柄定位读与同步原语。
        "fileSourceReadAt",
        "fileSinkSync",
        // STD-B1：文件删除、重命名与独占创建原语。
        "fileRemove",
        "fileRename",
        "fileCreate",
        // SYS-PROC：子进程退出状态原语。
        "processStatus",
        "processOutput",
        "fileMappingOpen",
        "fileMappingSize",
        "fileMappingReadSlice",
        "fileMappingClose",
        "processStatusWith",
        "processOutputWith",
        "fileCreateSymbolicLink",
    ]);
    let actual = first_names
        .symbols()
        .iter()
        .map(|symbol| symbol.name())
        .collect::<Vec<_>>();

    assert_eq!(actual, expected);
    assert_eq!(
        actual.iter().copied().collect::<BTreeSet<_>>().len(),
        expected.len()
    );
    assert_eq!(
        second_names
            .symbols()
            .iter()
            .map(|symbol| symbol.name())
            .collect::<Vec<_>>(),
        actual
    );
    for (symbol, builtin) in first_names
        .symbols()
        .iter()
        .take(BuiltinType::ALL.len())
        .zip(BuiltinType::ALL)
    {
        assert!(matches!(
            first_types.binding(symbol.id()),
            Some(super::ExternalTypeBinding::Builtin(bound)) if *bound == builtin
        ));
    }
    let binding = |name: &str| {
        let symbol = first_names
            .symbols()
            .iter()
            .find(|symbol| symbol.name() == name)
            .expect("standard symbol");
        first_types.binding(symbol.id()).expect("standard binding")
    };
    assert_eq!(
        binding("Copyable"),
        &ExternalTypeBinding::Capability(Capability::Copyable)
    );
    assert_eq!(
        binding("Transferable"),
        &ExternalTypeBinding::Capability(Capability::Transferable)
    );
    assert_eq!(
        binding("Hashable"),
        &ExternalTypeBinding::Capability(Capability::Hashable)
    );
    assert_eq!(
        binding("Equatable"),
        &ExternalTypeBinding::Capability(Capability::Equatable)
    );
    assert_eq!(
        binding("Comparable"),
        &ExternalTypeBinding::Capability(Capability::Comparable)
    );
    for (name, intrinsic) in [
        ("Box", IntrinsicTypeConstructor::Box),
        ("Rc", IntrinsicTypeConstructor::Rc),
        ("Array", IntrinsicTypeConstructor::Array),
        ("List", IntrinsicTypeConstructor::List),
        ("MutableList", IntrinsicTypeConstructor::MutableList),
        ("Map", IntrinsicTypeConstructor::Map),
        ("MutableMap", IntrinsicTypeConstructor::MutableMap),
        ("View", IntrinsicTypeConstructor::View),
    ] {
        assert_eq!(binding(name), &ExternalTypeBinding::Intrinsic(intrinsic));
    }
    for (name, callable) in [
        ("arrayOf", IntrinsicCallable::ArrayOf),
        ("listOf", IntrinsicCallable::ListOf),
        ("mutableListOf", IntrinsicCallable::MutableListOf),
        ("mapOf", IntrinsicCallable::MapOf),
        ("mutableMapOf", IntrinsicCallable::MutableMapOf),
        ("replace", IntrinsicCallable::Replace),
        ("swap", IntrinsicCallable::Swap),
    ] {
        assert_eq!(
            binding(name),
            &ExternalTypeBinding::IntrinsicCallable(callable)
        );
    }
    for (name, kind) in [
        ("textByteLength", super::StandardPrimitiveKind::ByteLength),
        ("textByteAt", super::StandardPrimitiveKind::ByteAt),
        (
            "textUtf8ErrorOffset",
            super::StandardPrimitiveKind::Utf8ErrorOffset,
        ),
        ("textCopyBytes", super::StandardPrimitiveKind::CopyBytes),
        ("textCopySlice", super::StandardPrimitiveKind::CopySlice),
        ("stdOutputWrite", super::StandardPrimitiveKind::StdoutWrite),
        ("stdErrorWrite", super::StandardPrimitiveKind::StderrWrite),
        (
            "stdOutputWriteBytes",
            super::StandardPrimitiveKind::StdoutWriteBytes,
        ),
        (
            "stdErrorWriteBytes",
            super::StandardPrimitiveKind::StderrWriteBytes,
        ),
        (
            "fileLoad",
            super::StandardPrimitiveKind::File(super::FileOperation::Load),
        ),
        (
            "fileWrite",
            super::StandardPrimitiveKind::File(super::FileOperation::Write),
        ),
        (
            "directoryLoad",
            super::StandardPrimitiveKind::File(super::FileOperation::DirectoryLoad),
        ),
        (
            "processExit",
            super::StandardPrimitiveKind::File(super::FileOperation::ProcessExit),
        ),
        (
            "mathDoublePow",
            super::StandardPrimitiveKind::Math {
                operation: super::MathOperation::Pow,
                double: true,
            },
        ),
        (
            "mathFloatPow",
            super::StandardPrimitiveKind::Math {
                operation: super::MathOperation::Pow,
                double: false,
            },
        ),
        (
            "timeMonotonicNanos",
            super::StandardPrimitiveKind::File(super::FileOperation::TimeMonotonicNanos),
        ),
        (
            "timeWallNanos",
            super::StandardPrimitiveKind::File(super::FileOperation::TimeWallNanos),
        ),
        (
            "timeSleepNanos",
            super::StandardPrimitiveKind::File(super::FileOperation::TimeSleepNanos),
        ),
    ] {
        assert_eq!(
            binding(name),
            &ExternalTypeBinding::IntrinsicCallable(IntrinsicCallable::Primitive(kind))
        );
    }
    for name in [
        "stdOutputWrite",
        "stdErrorWrite",
        "stdOutputWriteBytes",
        "stdErrorWriteBytes",
    ] {
        assert!(
            first_names
                .lookup(crate::name_resolution::Namespace::Value, name)
                .is_none()
        );
    }
    // SPEC-0927：NetHandle 与 socket 原语有编译器绑定，但都不进入全局查找。
    assert_eq!(
        binding("NetHandle"),
        &ExternalTypeBinding::Intrinsic(IntrinsicTypeConstructor::NetHandle)
    );
    for (name, kind) in [
        ("netTcpOpen", super::StandardPrimitiveKind::NetTcpOpen),
        ("netAdopt", super::StandardPrimitiveKind::NetAdopt),
        ("netLocalAddr", super::StandardPrimitiveKind::NetLocalAddr),
        ("netClose", super::StandardPrimitiveKind::NetClose),
        ("netTcpConnect", super::StandardPrimitiveKind::NetTcpConnect),
        ("netAccept", super::StandardPrimitiveKind::NetAccept),
        ("netRead", super::StandardPrimitiveKind::NetRead),
        ("netWrite", super::StandardPrimitiveKind::NetWrite),
        (
            "netShutdownWrite",
            super::StandardPrimitiveKind::NetShutdownWrite,
        ),
        ("netPeerAddr", super::StandardPrimitiveKind::NetPeerAddr),
        ("netUdpOpen", super::StandardPrimitiveKind::NetUdpOpen),
        ("netSendTo", super::StandardPrimitiveKind::NetSendTo),
        (
            "netReceiveFrom",
            super::StandardPrimitiveKind::NetReceiveFrom,
        ),
        ("netWriteRange", super::StandardPrimitiveKind::NetWriteRange),
        ("netReadRange", super::StandardPrimitiveKind::NetReadRange),
        (
            "netSendToRange",
            super::StandardPrimitiveKind::NetSendToRange,
        ),
        ("netUdpConnect", super::StandardPrimitiveKind::NetUdpConnect),
        ("netSend", super::StandardPrimitiveKind::NetSend),
        ("netResolve", super::StandardPrimitiveKind::NetResolve),
        ("netDeadline", super::StandardPrimitiveKind::NetDeadline),
        (
            "netTcpConnectTimed",
            super::StandardPrimitiveKind::NetTcpConnectTimed,
        ),
        (
            "netAcceptTimed",
            super::StandardPrimitiveKind::NetAcceptTimed,
        ),
        ("netReadTimed", super::StandardPrimitiveKind::NetReadTimed),
        ("netWriteTimed", super::StandardPrimitiveKind::NetWriteTimed),
        (
            "netReceiveFromTimed",
            super::StandardPrimitiveKind::NetReceiveFromTimed,
        ),
        (
            "netSendToTimed",
            super::StandardPrimitiveKind::NetSendToTimed,
        ),
        ("netSendTimed", super::StandardPrimitiveKind::NetSendTimed),
        (
            "netResolveTimed",
            super::StandardPrimitiveKind::NetResolveTimed,
        ),
    ] {
        assert_eq!(
            binding(name),
            &ExternalTypeBinding::IntrinsicCallable(IntrinsicCallable::Primitive(kind))
        );
        assert!(
            first_names
                .lookup(crate::name_resolution::Namespace::Value, name)
                .is_none()
        );
    }
    assert!(
        first_names
            .lookup(crate::name_resolution::Namespace::Type, "NetHandle")
            .is_none()
    );
    // SPEC-0915：Thread 与 spawn 原语有编译器绑定，但都不进入全局查找。
    assert_eq!(
        binding("Thread"),
        &ExternalTypeBinding::Intrinsic(IntrinsicTypeConstructor::Thread)
    );
    assert_eq!(
        binding("concurrentThreadSpawn"),
        &ExternalTypeBinding::IntrinsicCallable(IntrinsicCallable::ThreadSpawn)
    );
    assert!(
        first_names
            .lookup(crate::name_resolution::Namespace::Type, "Thread")
            .is_none()
    );
    assert!(
        first_names
            .lookup(
                crate::name_resolution::Namespace::Value,
                "concurrentThreadSpawn"
            )
            .is_none()
    );
    let error = first_names
        .symbols()
        .iter()
        .find(|symbol| symbol.name() == "error")
        .expect("standard error symbol");
    assert!(matches!(
        first_types.binding(error.id()),
        Some(ExternalTypeBinding::Function(signature))
            if signature.parameters.len() == 1
                && signature.parameters[0].mode == ParameterMode::Borrow
                && signature.parameters[0].ty
                    == EnvironmentType::Builtin(BuiltinType::String)
                && signature.return_type
                    == EnvironmentType::Builtin(BuiltinType::Nothing)
                && signature.effects == [EnvironmentFunctionEffect::Abort]
    ));
    let println = first_names
        .symbols()
        .iter()
        .find(|symbol| symbol.name() == "println")
        .expect("standard println symbol");
    assert!(matches!(
        first_types.binding(println.id()),
        Some(ExternalTypeBinding::Function(signature))
            if signature.parameters.len() == 1
                && signature.parameters[0].mode == ParameterMode::Borrow
                && signature.parameters[0].ty
                    == EnvironmentType::Builtin(BuiltinType::String)
                && signature.return_type
                    == EnvironmentType::Builtin(BuiltinType::Unit)
                && signature.effects == [EnvironmentFunctionEffect::PrintLine]
    ));
}

#[test]
fn abort_effect_accepts_only_the_standard_error_signature() {
    for (index, signature) in [
        EnvironmentFunction {
            parameters: Vec::new(),
            return_type: EnvironmentType::Builtin(BuiltinType::Nothing),
            effects: vec![EnvironmentFunctionEffect::Abort],
        },
        EnvironmentFunction {
            parameters: vec![EnvironmentParameter {
                mode: ParameterMode::Value,
                ty: EnvironmentType::Builtin(BuiltinType::String),
            }],
            return_type: EnvironmentType::Builtin(BuiltinType::Nothing),
            effects: vec![EnvironmentFunctionEffect::Abort],
        },
        EnvironmentFunction {
            parameters: vec![EnvironmentParameter {
                mode: ParameterMode::Borrow,
                ty: EnvironmentType::Builtin(BuiltinType::String),
            }],
            return_type: EnvironmentType::Builtin(BuiltinType::Unit),
            effects: vec![EnvironmentFunctionEffect::Abort],
        },
    ]
    .into_iter()
    .enumerate()
    {
        let mut names = NameEnvironment::new();
        let symbol = names
            .declare_function(format!("invalid{index}"))
            .expect("unique function");
        let mut types = TypeEnvironment::new(&names);
        assert!(matches!(
            types.bind_function(symbol, signature),
            Err(TypeCheckingError::InvalidExternalBinding)
        ));
    }
}

#[test]
fn print_line_effect_accepts_only_the_standard_println_signature() {
    for (index, signature) in [
        EnvironmentFunction {
            parameters: Vec::new(),
            return_type: EnvironmentType::Builtin(BuiltinType::Unit),
            effects: vec![EnvironmentFunctionEffect::PrintLine],
        },
        EnvironmentFunction {
            parameters: vec![EnvironmentParameter {
                mode: ParameterMode::Value,
                ty: EnvironmentType::Builtin(BuiltinType::String),
            }],
            return_type: EnvironmentType::Builtin(BuiltinType::Unit),
            effects: vec![EnvironmentFunctionEffect::PrintLine],
        },
        EnvironmentFunction {
            parameters: vec![EnvironmentParameter {
                mode: ParameterMode::Borrow,
                ty: EnvironmentType::Builtin(BuiltinType::String),
            }],
            return_type: EnvironmentType::Builtin(BuiltinType::Nothing),
            effects: vec![EnvironmentFunctionEffect::PrintLine],
        },
    ]
    .into_iter()
    .enumerate()
    {
        let mut names = NameEnvironment::new();
        let symbol = names
            .declare_function(format!("invalid{index}"))
            .expect("unique function");
        let mut types = TypeEnvironment::new(&names);
        assert!(matches!(
            types.bind_function(symbol, signature),
            Err(TypeCheckingError::InvalidExternalBinding)
        ));
    }
}
