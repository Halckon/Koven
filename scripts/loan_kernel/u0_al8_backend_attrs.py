"""U0 §3.3（AL8 / 之八 §3.2 / VE1 前置）：参数模式到后端 LLVM 别名与捕获属性映射原型。

非规范、不被编译器引用。对齐 docs/proposals/unsafe-aliasing-contract-outline.md §3.3：
- 核对参数可达类型图是否闭合并检测 RawCell（支持自递归/互递归，缺证据拒绝推导）；
- borrow x: T：递归不含 RawCell 可发射 readonly/nonnull/align；只要递归含 RawCell，严禁 readonly 与 noalias；
- inout x: T：无论是否含 RawCell 均可发射 noalias/nonnull/align（严禁 readonly）；
- own x: T（间接 owner 指针）：仅唯一独占 owner 可发射 noalias/nonnull/align，Rc/Arc 等共享句柄严禁 noalias；
- nocapture 双重前置：仅“未出现在 from/flows 中”不足以发射 nocapture，必须同时经独立捕获分析证实地址未经
  addressOf / ptr_to_int / FFI / 未证实 nocapture 的被调方逃逸。
"""
from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass
from typing import FrozenSet, List, Set, Tuple


@dataclass(frozen=True)
class TypeDef:
    name: str
    fields: Tuple[str, ...] = ()
    is_raw_cell: bool = False
    is_shared_handle: bool = False  # 如 Rc<T> / Arc<T>：底层载荷共享，不得对载荷标 noalias


@dataclass(frozen=True)
class ParamSpec:
    name: str
    mode: str  # borrow | inout | own
    ty_name: str
    in_from_or_flows: bool = False
    indirect_pointer: bool = True  # own 参数是否以间接 owner 指针表示


@dataclass(frozen=True)
class BodyEffects:
    """函数体与被调方的捕获分析摘要。"""
    has_unsafe_address_escape: bool = False  # addressOf / ptr_to_int / ffi_call 可能导致地址逃逸
    calls_unverified_callee: bool = False  # 调用了未证实 nocapture 的外部/不透明函数
    escaped_params: FrozenSet[str] = frozenset()  # 捕获分析发现地址可能逃逸的具名参数


class InvalidAttributeEvidence(ValueError):
    """参数或分析证据不完整时，拒绝整个属性推导。"""


class InvalidTypeEvidence(InvalidAttributeEvidence):
    """参数类型的可达定义不能闭合。"""


def _valid_name(name: str) -> bool:
    # 拒绝留白，不替调用方猜测两个名称是否指向同一个参数。
    return isinstance(name, str) and bool(name) and name == name.strip()


def contains_raw_cell(ty_name: str, types: Mapping[str, TypeDef]) -> bool:
    """完整检查可达类型图。即使已发现 RawCell，也不能漏查其余字段的证据。"""
    if not isinstance(types, Mapping):
        raise InvalidTypeEvidence(f"AL8_INVALID_TYPE: 类型 {ty_name!r} 缺少有效类型表")
    pending = [ty_name]
    visited: Set[str] = set()
    has_cell = False
    while pending:
        name = pending.pop()
        if not _valid_name(name):
            raise InvalidTypeEvidence(f"AL8_INVALID_TYPE: 无效类型名 {name!r}")
        if name in visited:
            continue
        tdef = types.get(name)
        if (
            not isinstance(tdef, TypeDef)
            or tdef.name != name
            or not isinstance(tdef.fields, tuple)
            or not isinstance(tdef.is_raw_cell, bool)
            or not isinstance(tdef.is_shared_handle, bool)
        ):
            raise InvalidTypeEvidence(f"AL8_INVALID_TYPE: 类型 {name!r} 的定义缺失或无效")
        visited.add(name)
        has_cell |= tdef.is_raw_cell
        pending.extend(reversed(tdef.fields))
    return has_cell


def is_nocapture_proven(param: ParamSpec, effects: BodyEffects) -> bool:
    """AL8 nocapture 双重前置条件：（1）不在 from/flows 中，且（2）捕获分析证实地址未逃逸。"""
    # dataclass 不会检查注解。先验证整份摘要，避免用 None 或字符串的真值推断权限。
    if (
        not isinstance(param, ParamSpec)
        or not _valid_name(param.name)
        or not isinstance(param.in_from_or_flows, bool)
        or not isinstance(param.indirect_pointer, bool)
    ):
        raise InvalidAttributeEvidence("AL8_INVALID_PARAM: 参数名、来源或传递标记无效")
    if not _valid_name(param.ty_name):
        raise InvalidTypeEvidence(f"AL8_INVALID_TYPE: 无效类型名 {param.ty_name!r}")
    if not isinstance(param.mode, str) or param.mode not in ("borrow", "inout", "own"):
        raise InvalidAttributeEvidence(f"AL8_INVALID_PARAM: 未知参数模式: {param.mode}")
    if (
        not isinstance(effects, BodyEffects)
        or not isinstance(effects.has_unsafe_address_escape, bool)
        or not isinstance(effects.calls_unverified_callee, bool)
        or not isinstance(effects.escaped_params, frozenset)
        or not all(_valid_name(name) for name in effects.escaped_params)
    ):
        raise InvalidAttributeEvidence("AL8_INVALID_EFFECTS: 逃逸标记或参数集合无效")
    return not (
        param.in_from_or_flows
        or param.name in effects.escaped_params
        or effects.has_unsafe_address_escape
        or effects.calls_unverified_callee
    )


def derive_backend_attrs(
    param: ParamSpec,
    types: Mapping[str, TypeDef],
    effects: BodyEffects,
) -> FrozenSet[str]:
    """按 U0 §3.3 AL8 推导允许发射的后端 LLVM 参数属性集合。"""
    nocapture = is_nocapture_proven(param, effects)
    has_cell = contains_raw_cell(param.ty_name, types)

    attrs: Set[str] = set()
    if param.mode == "borrow":
        attrs.update({"nonnull", "align"})
        if not has_cell:
            attrs.add("readonly")
        if nocapture:
            attrs.add("nocapture")
    elif param.mode == "inout":
        attrs.update({"noalias", "nonnull", "align"})
        if nocapture:
            attrs.add("nocapture")
    elif param.mode == "own" and param.indirect_pointer:
        attrs.update({"nonnull", "align"})
        if not types[param.ty_name].is_shared_handle:
            attrs.add("noalias")
    return frozenset(attrs)


def audit_proposed_attrs(
    param: ParamSpec,
    proposed: FrozenSet[str],
    types: Mapping[str, TypeDef],
    effects: BodyEffects,
) -> List[str]:
    """审计候选后端属性集合是否违反 AL8 禁止条件，返回所有违规项。"""
    try:
        allowed = derive_backend_attrs(param, types, effects)
    except InvalidAttributeEvidence as error:
        return [str(error)]
    forbidden = sorted(proposed - allowed)
    violations: List[str] = []
    for attr in forbidden:
        if attr == "readonly" and param.mode == "borrow" and contains_raw_cell(param.ty_name, types):
            violations.append(f"AL8_FORBIDDEN_READONLY: {param.name}({param.ty_name}) 递归含 RawCell，严禁 readonly")
        elif attr == "noalias" and param.mode == "borrow":
            violations.append(f"AL8_FORBIDDEN_NOALIAS: borrow 参数 {param.name} 不得标 noalias")
        elif attr == "noalias" and param.mode == "own" and not param.indirect_pointer:
            violations.append(f"AL8_FORBIDDEN_NOALIAS: 直接传值的 own 参数 {param.name} 没有间接指针槽")
        elif attr == "noalias" and param.mode == "own":
            violations.append(f"AL8_FORBIDDEN_NOALIAS: 共享句柄 own 参数 {param.name}({param.ty_name}) 严禁对载荷标 noalias")
        elif attr == "nocapture":
            violations.append(
                f"AL8_FORBIDDEN_NOCAPTURE: {param.name} 未同时满足无 from/flows 与独立捕获证明，严禁 nocapture"
            )
        else:
            violations.append(f"AL8_FORBIDDEN_ATTR: {param.name} 不允许发射属性 {attr}")
    return violations
