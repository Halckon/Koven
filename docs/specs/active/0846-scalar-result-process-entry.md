# SPEC-0846：进程入口显示内建标量错误

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护 Result 进程入口的内建 Display · **唯一真源**：本实施片及其验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | Phase 4、5 |
| 前置 Spec | [SPEC-0859](0859-result-process-entry.md)、[SPEC-0861](0861-nominal-result-display.md) |
| 路线图 | [L21](../../roadmap/by-stage.md#p4-文本与-io) |
| 语言规范 | [Guide 13 程序入口](../../guide/13-program-runtime-standard-library.md)、[Guide 03 Display](../../guide/03-types-generics.md#值语义能力) |

具备已实现 Display 的具体内建整数、Boolean 和 Char 作为入口 Result 的 Err 字段时，
使用现有标量格式规则和进程错误输出路径。先判定活动 Err，再显示实际载荷。
正常 Ok、运行输出顺序、错误前缀与结束状态仍由同一个入口合同决定。
名义及 String Error 沿各自现有格式与释放路径。

## 验收

冻结父候选的 Int、Boolean 和 Char 均在两入口通过 `check`，原生入口拒绝 Display 见证。
相同 Int 载体在普通函数中正常读取。修订后两宿主各通过 21 项合流原生回归。
新增用例在两入口对照八种整数边界、真假 Boolean、多字节 Char 和内嵌 NUL。
合流管道直接验证 `body`、唯一的 `drop` 和 Err 行顺序，Ok 退出 0，Err 退出 1。
