//! Phase 2 单文件类型检查与可供所有权阶段消费的 typed facts。
#![allow(unexpected_cfgs)]

mod argument_mapping;
mod argument_mapping_kernel;
#[cfg(kani)]
mod argument_mapping_kernel_kani;
#[cfg(test)]
mod argument_mapping_kernel_tests;
mod borrow_result;
mod borrow_result_kernel;
#[cfg(kani)]
mod borrow_result_kernel_kani;
#[cfg(test)]
mod borrow_result_kernel_tests;
mod call;
mod canonical;
mod canonical_kernel;
#[cfg(kani)]
mod canonical_kernel_kani;
#[cfg(test)]
mod canonical_kernel_tests;
#[cfg(test)]
mod checker;
mod compilation_unit;
mod constant;
mod constant_evaluation;
mod constant_evaluation_kernel;
#[cfg(kani)]
mod constant_evaluation_kernel_kani;
#[cfg(test)]
mod constant_evaluation_kernel_tests;
#[cfg(test)]
mod constant_evaluation_tests;
mod constant_graph;
mod constant_graph_kernel;
#[cfg(kani)]
mod constant_graph_kernel_kani;
#[cfg(test)]
mod constant_graph_kernel_tests;
mod constant_value;
mod constant_value_kernel;
#[cfg(kani)]
mod constant_value_kernel_kani;
mod construction;
mod container;
mod control_body;
mod declaration_frontier;
mod destructuring;
mod error;
mod expression_use;
mod expression_use_kernel;
#[cfg(kani)]
mod expression_use_kernel_kani;
#[cfg(test)]
mod expression_use_kernel_tests;
mod final_admission;
pub(crate) mod final_admission_kernel;
#[cfg(kani)]
mod final_admission_kernel_kani;
#[cfg(test)]
mod final_admission_kernel_tests;
mod flow_effects;
mod flow_effects_kernel;
#[cfg(kani)]
mod flow_effects_kernel_kani;
#[cfg(test)]
mod flow_effects_kernel_tests;
#[cfg(test)]
pub(crate) use final_admission::complete_file_types;
#[cfg(test)]
mod short_circuit_cost_tests;
#[cfg(test)]
mod single_flow_parity_tests;
pub use final_admission::{
    FinalCompilationUnitTypes, FinalTypeAdmissionError, FinalTypeAdmissionInternalError,
    UnitBodyAnalysisIdentity, UnitFinalTypeReceipt, complete_compilation_unit_types,
};
mod extension_binding_kernel;
#[cfg(kani)]
mod extension_binding_kernel_kani;
#[cfg(test)]
mod extension_binding_kernel_tests;
mod integer;
mod integer_range;
#[cfg(kani)]
mod integer_range_kani;
#[cfg(test)]
mod integer_range_tests;
mod intrinsic_type;
mod iteration;
mod literal_value;
mod literal_value_kernel;
#[cfg(kani)]
mod literal_value_kernel_kani;
mod map_descriptor;
mod map_iteration;
pub(crate) mod map_iteration_kernel;
#[cfg(kani)]
mod map_iteration_kernel_kani;
#[cfg(test)]
mod map_iteration_kernel_tests;
pub(crate) mod map_iteration_validation;
mod map_with_descriptor;
mod model;
mod non_null_assertion;
mod nullable_when;
mod nullable_when_kernel;
#[cfg(kani)]
mod nullable_when_kernel_kani;
#[cfg(test)]
mod nullable_when_kernel_tests;
mod ownership_primitive;
mod parameter;
mod projection;
mod range_type_uses;
mod range_type_uses_kernel;
#[cfg(kani)]
mod range_type_uses_kernel_kani;
#[cfg(test)]
mod range_type_uses_kernel_tests;
mod rc;
mod resource;
mod string;
mod string_length;
// SPEC-0966：按函数名登记的 String 白名单只剩历史单文件 oracle 与 F6 证明使用；
// 生产准入改由可信扩展声明统一绑定（trusted_extension）。
#[cfg_attr(not(any(test, kani)), allow(dead_code))]
mod text_extension;
mod text_primitive;
pub use text_extension::{BoundTextExtensionKind as TextExtensionKind, TextExtensionBinding};
pub use text_primitive::{FileOperation, MathOperation, StandardPrimitiveKind};

use crate::name_resolution::NameEnvironment;

#[cfg(test)]
use crate::{name_resolution::NameResolution, parser::ParsedFile, source::SourceMap};
#[cfg(test)]
use std::thread;

pub(crate) use expression_use::{ExpressionUse, collect_expression_uses};

pub use borrow_result::{BorrowReturnContract, BorrowReturnOrigin};
mod result_source;
mod result_source_kernel;
#[cfg(kani)]
mod result_source_kernel_kani;
#[cfg(test)]
mod result_source_kernel_tests;
mod source_authority;
mod source_authority_kernel;
#[cfg(kani)]
mod source_authority_kernel_kani;
#[cfg(test)]
mod source_authority_kernel_tests;
pub use call::*;
pub use compilation_unit::*;
pub use constant::*;
#[cfg(any(feature = "e2-two-source-test-support", feature = "two-source-unit"))]
pub(crate) use constant_value::decode_text as decode_string_literal_text;
pub use constant_value::{ConstValue, decode_char_literal};
pub use construction::*;
pub use container::*;
pub use error::TypeCheckingError;
pub use integer::*;
pub use integer_range::*;
pub use intrinsic_type::IntrinsicTypeConstructor;
pub use iteration::*;
pub use literal_value::{float_literal_core, integer_literal_magnitude};
pub use map_descriptor::*;
pub use map_iteration::*;
pub use map_with_descriptor::MapWithValueDescriptor;
pub use model::*;
pub use non_null_assertion::*;
pub use nullable_when::*;
pub use ownership_primitive::*;
pub use parameter::*;
pub use projection::*;
pub use rc::*;
pub use resource::*;
pub use result_source::{CallableResultSource, CarrierReturnContract, CarrierSourceMarker};
mod range_construction;
pub use range_construction::{RangeConstructionDescriptor, RangeSizeDescriptor, RangeSourceKind};
mod display;
pub use display::ProcessResultDisplay;
mod range_extension;
pub use range_extension::RangeExtensionBinding;
mod trusted_extension;
pub use string::*;
pub use string_length::MAX_STRING_BYTE_LENGTH;
pub use trusted_extension::TrustedExtensionBinding;

/// 构造一组共享身份、包含全部编译器内建类型的标准分析环境。
///
/// 名称与类型环境必须成对传递给后续 pass；每次调用都会创建新的 analysis owner，避免不同
/// 编译任务通过全局状态串联。
#[must_use]
pub fn standard_environments() -> (NameEnvironment, TypeEnvironment) {
    let mut names = NameEnvironment::new();
    let builtins = BuiltinType::ALL.map(|builtin| {
        let symbol = names
            .declare_type(builtin.name())
            .expect("BuiltinType::ALL names must remain unique");
        (symbol, builtin)
    });
    let capabilities = [
        (
            names
                .declare_type("Copyable")
                .expect("the Copyable capability name must remain unique"),
            Capability::Copyable,
        ),
        (
            names
                .declare_type("Transferable")
                .expect("the Transferable capability name must remain unique"),
            Capability::Transferable,
        ),
        (
            names
                .declare_type("Hashable")
                .expect("the Hashable capability name must remain unique"),
            Capability::Hashable,
        ),
    ];
    let intrinsics = [
        ("Box", IntrinsicTypeConstructor::Box),
        ("Rc", IntrinsicTypeConstructor::Rc),
        ("Array", IntrinsicTypeConstructor::Array),
        ("List", IntrinsicTypeConstructor::List),
        ("MutableList", IntrinsicTypeConstructor::MutableList),
        ("Map", IntrinsicTypeConstructor::Map),
        ("MutableMap", IntrinsicTypeConstructor::MutableMap),
        ("View", IntrinsicTypeConstructor::View),
    ]
    .map(|(name, intrinsic)| {
        (
            names
                .declare_type(name)
                .expect("intrinsic type names must remain unique"),
            intrinsic,
        )
    });
    let error = names
        .declare_function("error")
        .expect("the standard error function name must remain unique");
    let println = names
        .declare_function("println")
        .expect("the standard println function name must remain unique");
    let intrinsic_callables = [
        ("arrayOf", IntrinsicCallable::ArrayOf),
        ("listOf", IntrinsicCallable::ListOf),
        ("mutableListOf", IntrinsicCallable::MutableListOf),
        ("mapOf", IntrinsicCallable::MapOf),
        ("mutableMapOf", IntrinsicCallable::MutableMapOf),
        ("replace", IntrinsicCallable::Replace),
        ("swap", IntrinsicCallable::Swap),
        ("rangeView", IntrinsicCallable::RangeView),
        (
            "textByteLength",
            IntrinsicCallable::Primitive(StandardPrimitiveKind::ByteLength),
        ),
        (
            "textByteAt",
            IntrinsicCallable::Primitive(StandardPrimitiveKind::ByteAt),
        ),
        (
            "textUtf8ErrorOffset",
            IntrinsicCallable::Primitive(StandardPrimitiveKind::Utf8ErrorOffset),
        ),
        (
            "textCopyBytes",
            IntrinsicCallable::Primitive(StandardPrimitiveKind::CopyBytes),
        ),
        (
            "textCopySlice",
            IntrinsicCallable::Primitive(StandardPrimitiveKind::CopySlice),
        ),
    ]
    .map(|(name, callable)| {
        (
            names
                .declare_function(name)
                .expect("intrinsic callable names must remain unique"),
            callable,
        )
    });
    // SPEC-0879：浮点数学原语与文本原语同样全局声明、按授权源身份准入。
    // SPEC-0974 的 Pow 在 processExit 之后登记，保持既有标准符号编号不变。
    let mut math_primitives = [true, false]
        .into_iter()
        .flat_map(|double| {
            MathOperation::ALL
                .into_iter()
                .filter(|operation| *operation != MathOperation::Pow)
                .map(move |operation| StandardPrimitiveKind::Math { operation, double })
        })
        .map(|kind| {
            let StandardPrimitiveKind::Math { operation, double } = kind else {
                unreachable!("only math kinds are enumerated here")
            };
            let symbol = names
                .declare_function(operation.primitive_name(double))
                .expect("math primitive names must remain unique");
            (symbol, IntrinsicCallable::Primitive(kind))
        })
        .collect::<Vec<_>>();
    let stdout_write = names.register_stdout_write_primitive();
    let stderr_write = names.register_stderr_write_primitive();
    // SPEC-0896：Equatable 追加在末尾，保持既有标准符号编号不变。
    let equatable = names
        .declare_type("Equatable")
        .expect("the Equatable capability name must remain unique");
    // SPEC-0900：Comparable 继续追加在末尾。
    let comparable = names
        .declare_type("Comparable")
        .expect("the Comparable capability name must remain unique");
    // SPEC-0915：koven.concurrent 的隐藏类型与 spawn 原语继续追加在末尾。
    let concurrent = names.register_concurrent_names();
    // SPEC-0926：koven.io.File 的宿主原语继续追加在末尾，按授权 file 源准入。
    // SPEC-0942 的 ReadLine 与 SPEC-0965 的 DirectoryLoad 在 net 之后登记，见下文。
    let mut file_primitives = FileOperation::ALL
        .into_iter()
        .filter(|operation| {
            !matches!(
                operation,
                FileOperation::ReadLine
                    | FileOperation::DirectoryLoad
                    | FileOperation::ProcessExit
                    | FileOperation::TimeMonotonicNanos
                    | FileOperation::TimeWallNanos
                    | FileOperation::TimeSleepNanos
            )
        })
        .map(|operation| {
            let symbol = names
                .declare_function(operation.primitive_name())
                .expect("file primitive names must remain unique");
            (
                symbol,
                IntrinsicCallable::Primitive(StandardPrimitiveKind::File(operation)),
            )
        })
        .collect::<Vec<_>>();
    // SPEC-0927：koven.net 的 release token 与 socket 原语继续追加在末尾。
    let net = names.register_net_names();
    // SPEC-0942：stdinReadLine 继续追加在末尾，保持 net 符号编号不变；
    // SPEC-0965：directoryLoad 接在其后；SPEC-0969：processExit 再接其后。
    for operation in [
        FileOperation::ReadLine,
        FileOperation::DirectoryLoad,
        FileOperation::ProcessExit,
    ] {
        let symbol = names
            .declare_function(operation.primitive_name())
            .expect("file primitive names must remain unique");
        file_primitives.push((
            symbol,
            IntrinsicCallable::Primitive(StandardPrimitiveKind::File(operation)),
        ));
    }
    // SPEC-0974：mathDoublePow / mathFloatPow 接在 processExit 之后。
    for double in [true, false] {
        let symbol = names
            .declare_function(MathOperation::Pow.primitive_name(double))
            .expect("math primitive names must remain unique");
        math_primitives.push((
            symbol,
            IntrinsicCallable::Primitive(StandardPrimitiveKind::Math {
                operation: MathOperation::Pow,
                double,
            }),
        ));
    }
    // L6b：koven.time 原语接在 mathFloatPow 之后，保持既有标准符号编号不变。
    for operation in [
        FileOperation::TimeMonotonicNanos,
        FileOperation::TimeWallNanos,
        FileOperation::TimeSleepNanos,
    ] {
        let symbol = names
            .declare_function(operation.primitive_name())
            .expect("time primitive names must remain unique");
        file_primitives.push((
            symbol,
            IntrinsicCallable::Primitive(StandardPrimitiveKind::File(operation)),
        ));
    }
    let mut types = TypeEnvironment::new(&names);
    for (symbol, constructor) in [
        (concurrent.thread, IntrinsicTypeConstructor::Thread),
        (concurrent.sender, IntrinsicTypeConstructor::Sender),
        (concurrent.receiver, IntrinsicTypeConstructor::Receiver),
    ] {
        types
            .bind_intrinsic(symbol, constructor)
            .expect("koven.concurrent type symbols must match their type environment");
    }
    for (symbol, callable) in [
        (concurrent.spawn, IntrinsicCallable::ThreadSpawn),
        (concurrent.channel_open, IntrinsicCallable::ChannelOpen),
        (concurrent.send, IntrinsicCallable::ChannelSend),
        (concurrent.clone, IntrinsicCallable::SenderClone),
        (concurrent.receive, IntrinsicCallable::ChannelReceive),
    ] {
        types
            .bind_intrinsic_callable(symbol, callable)
            .expect("koven.concurrent callable symbols must match their type environment");
    }
    types
        .bind_intrinsic(net.handle, IntrinsicTypeConstructor::NetHandle)
        .expect("the koven.net token symbol must match its type environment");
    for (symbol, kind) in [
        (net.tcp_open, StandardPrimitiveKind::NetTcpOpen),
        (net.adopt, StandardPrimitiveKind::NetAdopt),
        (net.local_addr, StandardPrimitiveKind::NetLocalAddr),
        (net.close, StandardPrimitiveKind::NetClose),
        (net.tcp_connect, StandardPrimitiveKind::NetTcpConnect),
        (net.accept, StandardPrimitiveKind::NetAccept),
        (net.read, StandardPrimitiveKind::NetRead),
        (net.write, StandardPrimitiveKind::NetWrite),
        (net.shutdown_write, StandardPrimitiveKind::NetShutdownWrite),
        (net.peer_addr, StandardPrimitiveKind::NetPeerAddr),
        (net.udp_open, StandardPrimitiveKind::NetUdpOpen),
        (net.send_to, StandardPrimitiveKind::NetSendTo),
        (net.receive_from, StandardPrimitiveKind::NetReceiveFrom),
        (net.write_range, StandardPrimitiveKind::NetWriteRange),
        (net.read_range, StandardPrimitiveKind::NetReadRange),
        (net.send_to_range, StandardPrimitiveKind::NetSendToRange),
        (net.udp_connect, StandardPrimitiveKind::NetUdpConnect),
        (net.send, StandardPrimitiveKind::NetSend),
        (net.resolve, StandardPrimitiveKind::NetResolve),
        (net.deadline, StandardPrimitiveKind::NetDeadline),
        (
            net.tcp_connect_timed,
            StandardPrimitiveKind::NetTcpConnectTimed,
        ),
        (net.accept_timed, StandardPrimitiveKind::NetAcceptTimed),
        (net.read_timed, StandardPrimitiveKind::NetReadTimed),
        (net.write_timed, StandardPrimitiveKind::NetWriteTimed),
        (
            net.receive_from_timed,
            StandardPrimitiveKind::NetReceiveFromTimed,
        ),
    ] {
        types
            .bind_intrinsic_callable(symbol, IntrinsicCallable::Primitive(kind))
            .expect("koven.net primitive symbols must match their type environment");
    }
    types
        .bind_capability(equatable, Capability::Equatable)
        .expect("the Equatable capability symbol must match its type environment");
    types
        .bind_capability(comparable, Capability::Comparable)
        .expect("the Comparable capability symbol must match its type environment");
    types
        .bind_intrinsic_callable(
            stdout_write,
            IntrinsicCallable::Primitive(StandardPrimitiveKind::StdoutWrite),
        )
        .expect("the stdout primitive symbol must match its type environment");
    types
        .bind_intrinsic_callable(
            stderr_write,
            IntrinsicCallable::Primitive(StandardPrimitiveKind::StderrWrite),
        )
        .expect("the stderr primitive symbol must match its type environment");
    for (symbol, callable) in math_primitives {
        types
            .bind_intrinsic_callable(symbol, callable)
            .expect("math primitive symbols must match their type environment");
    }
    for (symbol, callable) in file_primitives {
        types
            .bind_intrinsic_callable(symbol, callable)
            .expect("file primitive symbols must match their type environment");
    }
    for (symbol, builtin) in builtins {
        types
            .bind_builtin(symbol, builtin)
            .expect("fresh builtin symbols must match their type environment");
    }
    for (symbol, capability) in capabilities {
        types
            .bind_capability(symbol, capability)
            .expect("fresh capability symbols must match their type environment");
    }
    for (symbol, intrinsic) in intrinsics {
        types
            .bind_intrinsic(symbol, intrinsic)
            .expect("fresh intrinsic type symbols must match their type environment");
    }
    types
        .bind_function(
            error,
            EnvironmentFunction {
                parameters: vec![EnvironmentParameter {
                    mode: ParameterMode::Borrow,
                    ty: EnvironmentType::Builtin(BuiltinType::String),
                }],
                return_type: EnvironmentType::Builtin(BuiltinType::Nothing),
                effects: vec![EnvironmentFunctionEffect::Abort],
            },
        )
        .expect("the standard error signature must satisfy its compiler-bound effect");
    types
        .bind_function(
            println,
            EnvironmentFunction {
                parameters: vec![EnvironmentParameter {
                    mode: ParameterMode::Borrow,
                    ty: EnvironmentType::Builtin(BuiltinType::String),
                }],
                return_type: EnvironmentType::Builtin(BuiltinType::Unit),
                effects: vec![EnvironmentFunctionEffect::PrintLine],
            },
        )
        .expect("the standard println signature must satisfy its compiler-bound effect");
    for (symbol, callable) in intrinsic_callables {
        types
            .bind_intrinsic_callable(symbol, callable)
            .expect("fresh intrinsic callable symbols must match their type environment");
        if matches!(
            callable,
            IntrinsicCallable::Primitive(
                StandardPrimitiveKind::ByteLength | StandardPrimitiveKind::ByteAt
            )
        ) {
            names.register_path_text_primitive(symbol);
        }
    }
    (names, types)
}

/// Historical file-local Phase 2 oracle, never a production stage entry.
#[cfg(test)]
pub(crate) fn check_types(
    sources: &SourceMap,
    parsed: &ParsedFile,
    names: &NameResolution,
    environment: &TypeEnvironment,
) -> Result<TypedFile, TypeCheckingError> {
    if parsed.source_id() != names.source_id() {
        return Err(TypeCheckingError::MismatchedNameSource);
    }
    if !environment.is_compatible_with_names(names) {
        return Err(TypeCheckingError::MismatchedNameEnvironment);
    }
    thread::scope(|scope| {
        thread::Builder::new()
            .name("koven-type-checker".to_owned())
            .stack_size(32 * 1024 * 1024)
            .spawn_scoped(scope, || {
                checker::check(sources, parsed, names, environment)
            })
            .map_err(|error| TypeCheckingError::CheckerThread(error.kind()))?
            .join()
            .map_err(|_| TypeCheckingError::CheckerThreadPanicked)?
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use crate::name_resolution::NameEnvironment;

    use super::{
        BuiltinType, Capability, EnvironmentFunction, EnvironmentFunctionEffect,
        EnvironmentParameter, EnvironmentType, ExternalTypeBinding, IntrinsicCallable,
        IntrinsicTypeConstructor, ParameterMode, TypeCheckingError, TypeEnvironment,
        standard_environments,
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
            "stdinReadLine",
            "directoryLoad",
            "processExit",
            "mathDoublePow",
            "mathFloatPow",
            "timeMonotonicNanos",
            "timeWallNanos",
            "timeSleepNanos",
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
        assert!(
            first_names
                .lookup(crate::name_resolution::Namespace::Value, "stdOutputWrite")
                .is_none()
        );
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
}
