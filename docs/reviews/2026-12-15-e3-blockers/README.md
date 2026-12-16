# E3 条件资源阻塞形状探针（2026-12-15）

> **性质**：评审探针，非规范 · **状态**：五类阻塞在 main `aa5f96ea7` 上仍全部失败 · **日期**：2026-12-15 · **读取时机**：E2/E3 线实现条件资源证明的后续形状时 · **唯一真源**：本目录的手写探针与重测结果

这些 `.ko` 是 Socket 线在 2026-12-14 至 12-15 手写的探针，记录 NET1 真实写法里条件关闭资源仍会被
拒绝的形状。失败时都只有一行，没有诊断码：

```
error: native build failed: ownership analysis contains deferred codegen facts
```

## 目录

- `c1-shapes/`：NET1 第 1 步时整理的形状（d0–d2、s1–s8、t1–t4）。
- `pr855-recheck/`：复查 #855（C1 标准库资源条件关闭）时的 v8、v11、a2_when 与 a4_cond_close。
- `pr879-check/`：复查 #879（`when` 形式的 a2）时的 x1–x4w、y1 与 a2_when。
- `c4/`：给 E2/E3 线 C4 用的四份原始探针，取自 2026-12-13 NET0 验收（项目文件
  `koven/reviews/net0-acceptance-2026-12-13/`），未改动，都不用网络。`c4_value_if.ko`、`c4_value_if2.ko`、
  `c4_value_when.ko` 是要修的三份：窄化后读成功侧 value class 的字段 `r.success.n`（分别在 `if (r is Ok)` 里
  比较后插值、直接插值、以及 `when (r) { is Ok -> … }` 里插值）。`c4_plain.ko` 是对照：错误侧 class 字段
  `r.error.code`。运行：`target/debug/kovenc build docs/reviews/2026-12-15-e3-blockers/c4/<名>.ko -o /tmp/<名> && /tmp/<名>`。
  修好后预期：c4_value_if 打印 `n true`，c4_value_if2 与 c4_value_when 打印 `n 5`，c4_plain 保持打印 `err 7`。
  在 main 8eb73269e 上：c4_plain 通过（`err 7`）；其余三份报 `frontend lowering failed with UnsupportedNode`。
- `c9/`：给 E2/E3 线 C9 用的两份原始探针，取自 2026-12-13 NET0 验收（项目文件
  `koven/reviews/net0-acceptance-2026-12-13/`），未改动。`c9_plain.ko` 不用网络：对 `if (r is Ok)` 里的
  `r.success.ip` 做 `when` 匹配（值类里的 enum 字段）；`a8_c9.ko` 是网络版：重复 bind 后在 `if (second is Err)`
  里读 `second.error.kind`。运行：`target/debug/kovenc build docs/reviews/2026-12-15-e3-blockers/c9/<名>.ko -o /tmp/<名> && /tmp/<名>`，
  也可用下面的 `tools/run.sh`。修好后预期：c9_plain 打印 `v4`；a8_c9 打印 `in-use`，两个监听 socket 各关闭一次。
  在 main 389c4a5f8 上仍失败：c9_plain 报 `frontend lowering failed with UnsupportedNode`，a8_c9 报
  `frontend lowering failed with InvalidModel`。
- `tools/run.sh`、`tools/fdcheck.py`：构建、在 strace 下运行并核对 close 次数。

用到 `TcpStream` 的探针（c1-shapes 下除 t2、t3 外的全部，以及 pr879-check/y1）需要 NET1 代码，
即 PR #887 / 分支 `codex/net1-tcp`；在只有 NET0 的 main 上会报 `L0080 unresolved name`。

## 运行方法

```bash
cargo build -p lang-cli --bin kovenc
docs/reviews/2026-12-15-e3-blockers/tools/run.sh target/debug/kovenc /tmp/e3out docs/reviews/2026-12-15-e3-blockers/*/*.ko
```

能构建的程序在 Linux 上用 `strace -f -e trace=socket,accept,accept4,close` 运行，`fdcheck.py` 把每个
socket/accept 返回的 fd 与其 close 对上，报告泄漏与重复关闭。通过的标准是退出码 0、输出符合预期、
每个 fd 在每条路径上恰好关闭一次。

## 五类阻塞与对应探针

| 类别 | 失败的探针 | 能通过的对照 |
|---|---|---|
| 1. 同一 unit 任何地方插值 Display 值（`${r.error}`、`${addr}`），整个 unit 的条件资源证明回退 | c1-shapes/d1、d2 | c1-shapes/d0（同样组合，不插值） |
| 2. 一个函数里有多个资源，按条件关其中一个 | c1-shapes/t2、t4、s2、s4、s5 | c1-shapes/t1（函数里只有一个流） |
| 3. 条件转移前后声明 `val`，以及循环 | c1-shapes/t3、s3、s8；pr855-recheck/v8、v11 | pr855-recheck/a4_cond_close |
| 4. Result 的 if/else 写法（a2_when 原形） | pr855-recheck/a2_when；pr879-check/a2_when、x2、x4、y1（NET1 的 connect 写法） | pr879-check/x1、x2w、x3、x4t（函数末尾的 `when`） |
| 5. `when` 之后再接语句 | pr879-check/x4w | pr879-check/x4t |

其余对照：c1-shapes/s1（循环里 connect + accept，无条件关闭）、s6（if 中提前 return，由析构关闭）。

## 2026-12-15 重测结果

在 main `aa5f96ea7`（#879 的合并提交）上构建不含 `TcpStream` 的探针，在 `codex/net1-tcp` `ed434cb77`
（该 main 加 NET1）上构建全部探针。与 2026-12-14 相比没有变化：

- **仍失败**：d1、d2、t2、t4、s2、s4、s5、t3、s3、s8、v8、v11、两个 a2_when、x2、x4、x4w、y1，都是上面那一行 deferred。
- **仍通过**：a4_cond_close、x1、x2w、x3、x4t（两个提交都过），t1、s1、s6、d0（只在含 NET1 的提交上构建）。
  d0 跑 100 轮，401 个 fd 各关一次；所有能构建的程序都没有泄漏或重复关闭。

注意：仓库的所有权影子门禁（`scripts/check_ownership_shadow.py`）会扫描所有已跟踪的 `.ko`。本分支只用于
传递探针，不打算合入 main；如需合入，应先确认这些故意失败的探针不影响该门禁。
