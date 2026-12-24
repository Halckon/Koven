# SPEC-1318：Copyable Elvis 右侧的纯标量调用、`if` 与名义/String 判等，以及 `String?.clone()`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 Elvis 右侧回退操作数、`String?.clone()` 与具名 `String` 借用实参的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@769de5c30` |
| 所属 Phase | 2、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)（保持 `v0.99`，不升级版本） |

## 目标与边界

接通以下已启用但原生编译报 `UnsupportedNode` 的组合，回退只在左侧为空时执行：

- 右侧标量回退的操作数可以是标量调用、纯 `if`、名义值判等与 `String` 判等；调用实参可以是字面量、名称、字段读取或其纯标量运算。
- 值类构造回退的实参可以是标量调用与 `if`。
- `String?.clone()` 与非空 `String?.clone()` 返回 `String?`，原值保留。
- owned Elvis 左侧的直接调用可以借用具名 `String` 实参。

Copyable 回退能正常结束时，所有权规划在两条边都登记分支析构；否则回退里最后一次借用的资源在跳过回退的路径上没有析构，编译以内部错误结束（随机门禁种子 43 发现）。

### 显式边界（未纳入本片）

- 字段接收者的 `k.s?.clone()` 不在本片。
- 左侧直接调用的标量实参可以是字段读取或纯标量运算（如 `opt(h.n) ?: 0`），已在本片覆盖。

## 验收

- `elvis_fallback_operands`：10 个双入口用例，含回退只在空值边按源码顺序执行，以及 owned 局部在两条边各析构一次。
- `elvis_value_delivery`：`safe_string_clone_lowers_nullable_and_non_null_receivers` 与 `owned_elvis_accepts_borrowed_string_call_argument`。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 双入口回归 | `native_cli elvis_fallback_operands` | 10 passed |
| 双入口回归 | `native_cli elvis_value_delivery` | 全部通过，含本片 2 个用例 |
| 前端事实 | `lang-frontend --test string_clone` | 19 passed |
| 分支析构 | `native_cli narrowing_after_exit` 的 `values_last_used_by_an_elvis_fallback_are_dropped_on_both_paths` | 通过 |

合流批次的全量结果见 [SPEC-1322](1322-v1-n03-nullable-inline-boundaries.md)。

## 未运行项

- Linux、ASan/LSan 与 `leaks` 由合并候选 CI 或后续复核覆盖，本机未运行。
