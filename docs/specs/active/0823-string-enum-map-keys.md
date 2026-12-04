# SPEC-0823：含 String 载荷的枚举 Map 键

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护含 String 的非泛型枚举键时 · **唯一真源**：本切片验收，语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 候选基点 | `27c0664eaf7e436ac965486c290bc7df9542a870` |
| 所属 Phase | Phase 2、4、5 |
| 前置 Spec | [SPEC-0600](0600-structural-map-keys.md)、[SPEC-0821](0821-copyable-enum-map-keys.md) |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力) |

## 合同

非泛型枚举的 Map 键沿用 SPEC-0821 的全部变体结构校验，String payload 使用既有字节哈希和
等值能力。嵌套枚举按同一规则判定。MoveOnly 来源进入既有 Map owner 路径。查询借用键，
覆写或删除释放旧槽中已拥有的键，移交只读 Map 保留现有条目。空变体仍跳过载荷访存。
泛型枚举及枚举和值类混合载荷继续沿现有准入处理。

## 验收

- 冻结 Linux 基线的单文件与项目使用完全相同的源码字节。四次 check、run 均报三个 L0161，
  覆盖函数签名、泛型 Hashable 上界和 Map 构造。
- macOS arm64 候选的前端 28 项、后端 4 项和原生 8 项通过。相同输入的两个入口均通过
  check、run，stdout 精确为 `owned keys\n`。普通分配身份计数确认四个 String clone
  与 Map 桶缓冲区分别释放一次。
- 合流后的固定 Linux 候选通过原生析构回归。同一固定源码的两个入口各通过 check、run，
  观察值逐条与 macOS 候选一致。正式双宿主 CI 与 Linux sanitizer 待验。
