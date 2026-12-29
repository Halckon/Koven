# V1 真实程序核查表

14 个领域的 28 个目标共用 24 个冻结构建入口。下表以 SPEC-1539 为起点。后续每批只更新所测范围，增量见表后记录。
各批输入与版本不同，部分样本重叠，不能相加或视为同一版本的全量验收。

按[回放说明](README.md)用 [stage.py](stage.py) 从验证提交 `1acda016f2784af1ed9c27faf22a32bf3b045143`
导出并应用补丁。`$p` 指导出目录中的 `bench/v1`。目标和构建名取自 `$p/portable.py` 的 `TARGETS`，
入口按 `$p/baseline.py` 的 `PROJECTS` 解析。构建名不同的目标用箭头标出。

- `text/linesort.run` 表示 `--project "$p/text/project.toml" --entry linesort.run`，其余项目同理。
  `./` 指 `$p` 根项目，单文件直接构建。入口后括号内是冻结调用参数。
- 转接或扩展列沿用同一项目。表中列出主要驱动，`programs/` 下的驱动从 `$p` 执行。
  带 `$p/` 的原驱动随冻结语料导出，默认使用冻结编译器。编号链接到当批验收和宿主记录。

| 领域 | 目标 | 冻结入口 | 转接或扩展 | 回放驱动 | 历史证据与边界 |
|---|---|---|---|---|---|
| 算法 | `sort` | `text/linesort.run` | 字节直出，文件转接用 `--bytes-to` | [byte_replay.py](programs/byte_replay.py) | [1444](../../docs/archive/specs/1444-survey-byte-streams.md) macOS 原始字节 27/27。诊断中的文件名仍用 UTF-8。 |
| 算法 | `tsort` | `tsort.ko` | 直出及 `--bytes-to` | [tsort_checks.py](programs/tsort_checks.py)、[tsort_graph_checks.py](programs/tsort_graph_checks.py) | [1528](../../docs/archive/specs/1528-v1-stream-costs.md) 12 组字节、12 组图均验双路径，另验 512 个边集。[1545 路径](programs/tsort_paths.py)两种入口各 51/51。[1546 合并流](programs/tsort_stream_checks.py)直写管道 8/24，转接 24/24。 |
| 数据结构 | `countwords` | `text/countwords.run` | 标准输入，语料经 `normalize.py` 归一 | [countwords_checks.py](programs/countwords_checks.py) | [1528](../../docs/archive/specs/1528-v1-stream-costs.md) 十倍语料 32,187 行匹配，允许同频组内换序。1545 目录标准输入与空白边界匹配。超长词拒绝时机与超过 64 MiB 的输入仍有差异。 |
| 数据结构 | `beanstalkd` → `service` | `network/server.run`（`jobs`） | `jobs --serve` 配合 `--wal` | [wal_replay.py](programs/wal_replay.py)、[wal/replay.py](wal/replay.py) | [1424](../../docs/archive/specs/1424-v1-survey-repairs.md) v5/v7 日志六对交叉恢复通过。旧断言要求无引号，双方均带引号，未验断电。 |
| POSIX | `wc` | `text/wc.run` | 显式 `--utf8`、`--regular-stdin` | [wc_checks.py](programs/wc_checks.py) | [1528](../../docs/archive/specs/1528-v1-stream-costs.md) 核对 36 条字节、1 条多文件和 33 条 UTF-8 样本，含 0xA0。未读取 POSIXLY_CORRECT。 |
| POSIX | `cat` | `cat.ko` | 直接写标准输出 | [cat_checks.py](programs/cat_checks.py) | [1527](../../docs/archive/specs/1527-v1-input-replay.md) 33 条命令、60 条扩展和 11 条流与错误对照通过。[1545 路径](programs/cat_paths.py)56/56。每文件整体读入，上限 64 MiB。 |
| 线程 | `mapreduce` | `mapreduce.ko` | 另验 `--channel`、`--after-join` | [mapreduce_oracle.py](programs/mapreduce_oracle.py) | [1533](../../docs/archive/specs/1533-v1-mapreduce-events.md) 三模式 288 次事件与求和通过。默认模式用写线程串行输出，长行无跨线程原子性保证。 |
| 线程 | `pigz` → `minigzip` | `codec/gzip.run`（`--parallel`） | 复用冻结入口，解压另有 `gzip.unpigz` | [gzip_checks.py](programs/gzip_checks.py)、[byte_replay.py](programs/byte_replay.py) | [1496](../../docs/archive/specs/1496-v1-terminal-replay.md) macOS 复跑 make test 和 13 项独立检查。Linux 未复跑完整配方。 |
| 文本 | `minigrep` | `text/minigrep.run` | 原样 `minigrep.book`，忽略大小写用 `minigrep.testInsensitive`，冻结入口转接 `--ignore-case` | [rust_book.sh](rust_book.sh) | [1498](../../docs/archive/specs/1498-v1-rust-book.md) 原样 CLI 14/20，分支和转接各 14/14。差异为四项环境变量和两项路径诊断。1543 路径更新后原样 16/20，余下 4 项与环境有关。 |
| 文本 | `rg` | `./rg.run` | 字节直出，预处理需宿主进程 | [rg_mode_checks.py](programs/rg_mode_checks.py)、[rust_text.py](rust_text.py) | [1473](../../docs/archive/specs/1473-v1-record-replay.md) 344 项模式、143 项字节和 88 项诊断与 Unicode 对照通过。非 UTF-8 文件名原测在 Linux 失败，macOS 提前返回。 |
| 序列化 | `xsv` | `text/csvtool.run` | 宿主时间传给 `csvtool.timedFrequency`，目录由宿主代建 | [xsv/run.sh](xsv/run.sh) | [1502](../../docs/archive/specs/1502-v1-xsv-join.md) 连接 1,014 项、展开 238 项匹配。索引与错误原生 48/51，分区与拆分原生 16/18，转接后补齐。 |
| 序列化 | `jq` | `text/jq.run` | macOS 用 `jq.runDarwin`，宿主参数另验 | [jq_files.sh](jq_files.sh) | [1539](../../docs/archive/specs/1539-v1-collection-outputs.md) 各宿主排序 6,267/6,267。上游跨宿主顺序可不同，Linux 连续输入仍有 12/24 条实际路径错误前缀差异。 |
| 密码学 | `b2sum` | `b2sum.ko` | 冻结公开向量 | `$p/hash_cases.py` | [1424](../../docs/archive/specs/1424-v1-survey-repairs.md) 沿用公开向量及 CLI 互操作范围。无新增逐项回执，不评价安全性。 |
| 密码学 | `b3sum` | `b3sum.ko` | 直接 `--raw`，文件转接用 `--raw-to` | [b3_cli_tests.py](programs/b3_cli_tests.py)、[b3_output_checks.py](programs/b3_output_checks.py) | [1490](../../docs/archive/specs/1490-v1-codec-cli-replay.md) 原 CLI 9/9，补充 192/192。仅验功能互操作，未扩展文件名编码或输入上限。 |
| 二进制与压缩 | `minigzip` | `codec/gzip.run` | 独立流入口 `gzip.minigzip` | [gzip_checks.py](programs/gzip_checks.py)、[inflate_checks.py](programs/inflate_checks.py) | [1496](../../docs/archive/specs/1496-v1-terminal-replay.md) 与 pigz 共验 22 项命令和四条管线。macOS 另验 15 项，zlib 的 example 系列仍用 C。 |
| 二进制与压缩 | `pngtest` → `png` | `codec/png.run` | 显式输出路径转接 CTest | [png_filter_checks.py](programs/png_filter_checks.py) | [1490](../../docs/archive/specs/1490-v1-codec-cli-replay.md) 核对四张固定图和合成边界的像素、元数据与滤波，转接两项通过。单参数只读，未要求编码字节相同。 |
| 解释器 | `lox` | `text/lox.run` | 实时与文件用原入口，录制用 `lox.replay` | [clox/run.sh](clox/run.sh) | [1538](../../docs/archive/specs/1538-v1-clox-captures.md) 固定清单 279/285，含全部 125 个原文件。实时 85/103，录制 103/103，1544 修正失活标量后 32 项捕获匹配，对象回收另列。 |
| 解释器 | `goawk` | `text/goawk.run` | macOS 用 `goawk.runDarwin` | [awk_cli_upstream.py](programs/awk_cli_upstream.py)、[awk_abort_checks.py](programs/awk_abort_checks.py) | [1539](../../docs/archive/specs/1539-v1-collection-outputs.md) 中止与路径 89 条退出和双流均匹配。文件快照仅 42 条匹配，另 47 条按保护规则保留原文件。 |
| 存储 | `bbolt` | `storage/bolt.info` | 原测走进程桥，字节文件用 `--bytes-to` | [bolt_option_checks.py](programs/bolt_option_checks.py)、[bolt_upstream.py](programs/bolt_upstream.py) | [1532](../../docs/archive/specs/1532-v1-schedules-and-bolt-flags.md) 两种页大小合计 76/76，原版和桥接各 17 个叶测试。未验事务并发和崩溃恢复。 |
| 存储 | `leveldb` | `storage/logfile.dump` | 另建 `logfile.write`、`logfile.restore`、`logfile.snapshot` | [leveldb/run.sh](leveldb/run.sh) | [1500](../../docs/archive/specs/1500-v1-leveldb-log.md) 25 组双向互操作，另验 99 个截断点。[1547 目录](programs/level_db_checks.py)验证 10 个关闭后的真实数据库。未复写在线引擎。 |
| Web | `rust-book` → `service` | `network/server.run`（`web`） | 四线程版 `server.pool` | [rust_book.sh](rust_book.sh) | [1498](../../docs/archive/specs/1498-v1-rust-book.md) 五组十个响应逐字节匹配，另验九次复用。主线程保留连接，未验慢读或调度公平性。 |
| Web | `mongoose` → `service` | `network/server.run`（`static`） | 多连接用 `static --serve` | [http_checks.py](programs/http_checks.py)、[http_schedule.py](programs/http_schedule.py)、[slow_http.py](programs/slow_http.py) | [1459](../../docs/archive/specs/1459-v1-stream-replay.md) 四项交错读取和 32 项条件与范围请求通过。文件读取与内容标记计算仍同步，无全局内存上限。 |
| 交互 | `kilo` → `events` | `terminal/events.run`（`edit`） | 宿主伪终端转发至 `kilo` | [kilo_checks.py](programs/kilo_checks.py)、[host_tty.py](programs/host_tty.py) | [1496](../../docs/archive/specs/1496-v1-terminal-replay.md) 61/61，含搜索、保存、窗口变化与终端恢复。1541 搜索与导航再验 46、26 组，均匹配。 |
| 交互 | `bubbletea` → `events` | `terminal/events.run`（`timer`） | 轨迹用 `timer-trace`，伪终端转发至 `timer-live` | `$p/terminal_cases.py`、[host_tty.py](programs/host_tty.py) | [1496](../../docs/archive/specs/1496-v1-terminal-replay.md) macOS 核对 66 条轨迹和六种交互。Linux 仅对照固定轨迹摘要。 |
| 科学计算 | `fft` | `fft.ko` | 直接流和文件，复用 testkiss.py | [fft_upstream.py](programs/fft_upstream.py)、[fft_checks.py](programs/fft_checks.py) | [1459](../../docs/archive/specs/1459-v1-stream-replay.md) 复数、实数各三例最低 91.9 dB，另 132 项至少 90 dB。超出有限 binary32 时拒绝输出，上游可输出无穷。 |
| 科学计算 | `matmul` | `matmul.ko` | 仅校验副本放宽 `--dump` 尺寸 | [matrix_costs.py](matrix_costs.py) | [1497](../../docs/archive/specs/1497-v1-exchange-patterns.md) 39 种尺寸的完整乘积按 1e-12 容差比对。跨宿主只核对中心值和元素数。 |
| 业务与时间 | `ledger` | `text/ledger.run` | 表达式与报表分开回放 | [ledger_eval_checks.py](programs/ledger_eval_checks.py)、[ledger_context_checks.py](programs/ledger_context_checks.py)、[posting_reports.py](posting_reports.py) | [1537](../../docs/archive/specs/1537-v1-ledger-context.md) 表达式 1,040 条及单列 29 条、报表 211 条及 132 条均匹配。eval 仅维护会话内直接报价，未验证全量兼容。 |
| 业务与时间 | `cronexpr` → `cron` | `text/cron.run` | CLI 直测，Go 原测用进程桥 | [cron_field_checks.py](programs/cron_field_checks.py)、[cron_layout_checks.py](programs/cron_layout_checks.py)、[cron_go_checks.py](programs/cron_go_checks.py) | [1532](../../docs/archive/specs/1532-v1-schedules-and-bolt-flags.md) 表达式 130/130、格式与参数 135/135。四个使上游崩溃的空区间单列，未覆盖守护进程或时区数据库。 |

## SPEC-1540 增量

[定向命令](README.md#命令行与静态-http-行为)保留上表的历史基点。本批只重建三个入口。

- [wc](programs/wc_command_checks.py) 区分参数缩写、文件清单、错误引用和列宽。
  GNU 按操作数的元数据预估列宽，重复的普通文件标准输入每次都计大小，但内容只读一次。
  管道不贡献文件大小。Koven 通过宿主提示和首次读取量模拟，已偏移的描述符仍缺少可靠元数据。
- [sort](programs/sort_numeric_checks.py) 区分 C 空白与 Unicode 空白，十六进制指数与尾数共同舍入。
  历史 `-nu` 中多行数字键相等时，保留哪一行仍有两组差异。
- [Mongoose](programs/http_mime_checks.py) 补七种静态文件类型并按原版区分大小写。
  使用回环上的真实服务器，范围限于静态响应，未运行整个上游单元套件。

### 如何判断绕路

1. 先对照原版及直接入口。参数、数值解析和媒体类型表可以在复写程序内修正。
2. 同一输入仅加宿主提示重新运行。标准输入类型和 locale 由宿主提供。
   [环境变量探针](book-probes/direct/env.ko)可通过 [双入口检查](book_probes.py)复验。
   标准库没有导出 getenv。非目录和路径不存在共用 NotFound，当前逐层枚举父目录确认。
3. 对 check 成功而 build 失败的情况保留源码和诊断，例如
   [直接遍历](goawk-probes/direct/split_parts.ko)和[局部绑定](goawk-probes/alternative/split_parts.ko)。
   与语言限制、缺少标准库接口、复写结果不一致分开记录。
4. 功能对齐后才在同宿主、同输入上比较上游、绕路版、补齐后的直接版本。
   目录枚举增加系统调用，整文件缓冲占用与输入相关。尚未计时的路径不填倍率。

## SPEC-1541 终端增量

同一 `terminal/events.run` 的两个模式均经 [host_tty.py](programs/host_tty.py) 转接。
[运行说明](README.md#kilo-与-bubble-tea-终端回放)列出原版版本和定向命令。

- Kilo 在 61 个原有会话之外，按[搜索显示及编辑](programs/kilo_render_checks.py)和
  [导航与退出保护](programs/kilo_navigation_checks.py)分别核对 46 和 26 个会话。
  仍保留原版 Home/End 插入异常字节等行为差异，不复制无效下标访问。
- Bubble Tea 的[计时器](programs/timer_key_checks.py)核对 Go 原模型 66 条事件轨迹、
  原版与候选各 45 次 PTY 会话，另对候选核对 4 种传输分片。只实现示例绑定所需的按键子集。
- [编译器问题优先级](compiler-gaps.md)按主干复测结果区分内部错误、构建失败与语言边界。

## SPEC-1542 Ledger 会话增量

[会话与金额对照](programs/ledger_session_checks.py)沿用 `text/ledger.run`，独立于上游
1,069 条表达式清单。[复跑命令](README.md#ledger-会话批次与金额比较)同时列出输入约束和排除项。
前批候选在这 903 条中匹配 305 条。派生用例覆盖作用域、文件名、批次和金额顺序，
不能据此推算全部 Ledger 命令的通过率。通用延迟求值、超过定点精度的金额运算和
`--lots-actual` 仍在范围外。

## SPEC-1543 命令行输入增量

[路径对照](programs/minigrep_paths.py)在 macOS 上从 7/24 提升至 24/24，minigrep 原样 CLI
从 14/20 提升至 16/20。另有 3 个文件别名仍报不同错误，6 个环境输入中 4 个不同。
[jq 程序名](programs/jq_program_name.py)对同一批 24 份输入各换三个进程名，
48/72 完全匹配，24/72 仅错误前缀不同。[复跑方法](README.md#minigrep-路径和-jq-程序名)区分严格比较与已知差异。

## SPEC-1544 错误恢复和同值代表行

[交互捕获](clox/captures.py)保留前批 32 个输入，另验[标量和对象覆盖](clox/inactive.py)。
后者的对象负控只核对 Koven 实时与录制两种入口。[编译器第 19 组](compiler-gaps.md#第-19-组的复现与定位)
说明为何通过可变形参清除失活标量。原先依赖无损读取字节和行尾的实时输入差异另列。
[同值选择](programs/sort_representative_checks.py)在 macOS 复现了两条旧差异，52 条中
12 条完全匹配，另 40 条的数值键均为零，但原程序与复写保留了不同的行。

[原生 Linux](../../docs/archive/specs/1544-v1-clox-and-ties.md)的 52 条代表行全部匹配，Koven 两端保留的行相同。

## SPEC-1545 文件错误与目录标准输入

macOS ARM64 下以同一组父路径分别验证 cat 和 tsort。前者还比较出错后继续读文件、合并追加和重复标准输入，
严格匹配从 28/56 提升到 56/56。后者直出、写文件两种模式各从 36/51 提升到 51/51。
tsort 循环图单独比较双流。合并输出时 `b c c b` 的诊断与顶点顺序仍不同。
两者各另有 5 条诊断未对齐，分别涉及指向文件的软链、大小写别名、Unicode 别名、循环链接和超长名称。
目录回查只在缺失错误后执行，按组件向上查找，每次最多列 8192 项。它会增加目录系统调用和临时分配，
无法保证目录在两次访问之间不变。识别非空目录依赖当前标准库的条目超限描述，以区别宿主资源超限。

countwords 的 22 条既有输入、18 条扩展和目录标准输入分别与 Go 对照。同频词允许交换位置。
目录类型要额外检查标准输入路径，在 Darwin 还可能枚举描述符。只写管道的错误文字和开放管道中
65536 字节长词的拒绝时机仍有差异。整体读入没有解决流式处理问题。本批未测耗时。

[1545 原生 Linux](../../docs/archive/specs/1545-v1-command-errors.md)也通过上述严格项。
两条命令的宿主诊断各有 2/5 匹配。仍有差异的是指向普通文件的软链接子路径、循环链接与超长名称。

## SPEC-1546 CSV 切片与统计、拓扑排序输出

- 上游 xsv 的 44 条切片、250 条统计测试在修改前后均通过。[切片差分](programs/slice_cases.py)
  从 57/280 到 280/280。范围外的坏行不再使切片退出，范围内的首个坏行保留前缀与原版位置。
  [索引互读](programs/index_cases.py)包含 TSV、非法 UTF-8、索引跳转时的 BOM 以及坏行前的部分索引。
  复写会读入整个文件并核对所选行偏移，缺少文件修改时间和定位读。未模拟任意损坏索引。
- [统计](programs/xsv_stats.py)从 27/81 到 81/81。显式任务数决定混合列的数值前缀分块，
  并发仍按列复制，默认 CPU 数、浮点合并次序和所有 NaN 排列不作一致性承诺。
  在 macOS 另用 release 原版覆盖 4 条整数溢出。debug 原版会中止，不能将这 4 条计入 debug 结果。
- tsort 原生直写在管道和文件合并标准错误时各 8/24 与 sbase 一致，另 16 条各自与上轮原生程序逐字节相同。
  显式转接用 Python 读取输出描述符类型和块大小，Koven 在至多一个块内缓冲。两种合并方式各 24/24，
  真实伪终端两种入口各 4/4。关闭描述符的诊断和非 glibc Linux 未覆盖。
- 本批数值为 macOS ARM64 定向结果。分组存在重叠，未做性能测试。

[1546 原生 Linux](../../docs/archive/specs/1546-v1-slice-stats-graph.md)已核对原版 294 条、切片 280 条、统计 81 条、
索引互读 9 组和编译器观测 24 条。tsort 两种合并流各为直写 8/24、转接 24/24。release 溢出仅在 macOS 验证。

## SPEC-1547 LevelDB 离线目录快照

新增 [LevelDB 目录读取](README.md#leveldb-批次日志互操作)。按默认比较器、清单中的存活文件、
最后可见序号和完整日志批次合并。macOS ARM64 对照原版迭代器 10/10，合计 261 行。
另测 37 项清单和日志、164 项表文件与输出。其中包含有意损坏的输入，拒绝时不能输出部分结果。
[第 21 组](compiler-gaps.md#第-21-组的最小复现)用局部借用绕过两级字段传参的构建拒绝。
每个文件整体读入，保存十六进制键值、已见操作和墓碑，再对键排序。此批没有测量时间或峰值内存。

## PNG 和 pigz 增量

[PNG 驱动](programs/png_suite.py)对照上游根层 PNGSuite 51 张、testpngs 106 张与生成图 75 张，
旧版 139/232，新版 232/232。旧版的 93 个差异均丢失 Adam7 标志。原版 pngtest 在三张图交换
gAMA 和 sBIT 的顺序，复写仍核对原顺序。另回放两项原版 CTest。各驱动的样本有重合。

[pigz 原配方](programs/pigz_replay.py)在 macOS 复验两套程序各 13 组、54 个独立命令。
[列表](programs/gzip_list_checks.py)覆盖 gzip 的 -l、-lt，非详细模式，未覆盖其他容器的列表。
[损坏流](programs/gzip_list_corrupt.py)和[退化码表](programs/gzip_list_boundaries.py)区分跳过坏操作数与严格解压失败。
系统 libz 快速路径偶尔合并两种非法码诊断，另测的 1460 个输入中有 7 个仅文案不同。

V1 无 lstat。每个具名操作数需读取父目录快照，最多 65536 项，按精确名称查找。
没有原子性保证，大小写和 Unicode 等价路径、不可列举的目录、强制跟随目录链接和命名管道仍有差异。
[问题 22](compiler-gaps.md#第-22-组的最小复现)另需提取只读遍历函数。未测快照或调用耗时。

## Ledger 批次与隐式对手分录

[批次清单](programs/ledger_lot_inventory.py)用固定上游读取器筛选 baseline、regress、manual
中带批次显示参数的 248 条断言，含两条 print 管道。原版逐条核对期望输出和退出状态。
候选从 133 条匹配增至 164 条，未丢失旧匹配。55 条明确不支持，另有 29 条其他差异。
驱动固定清单、逐条分类和通过项的原始双流摘要。驱动成功表示复现这份清单，仍有 84 条差异。

| 明确不支持的入口 | 条数 |
|---|---:|
| --lot-matching 出售配对 | 24 |
| C 换算指令 | 13 |
| 账户 value 子指令 | 7 |
| 匿名余额格式或顺序 | 5 |
| --equity、--average-lot-prices | 各 2 |
| 高精度手写批次、top_amount | 各 1 |

[批次报表](programs/ledger_lot_checks.py)与[多商品](programs/ledger_multi_checks.py)的原测互有重叠，
也与上述清单重叠。[精度对照](programs/ledger_lot_precision.py)同时核对持仓和对手账户。
按交易当时的结算精度处理计算单价，保留固定成本标志和批次首次来源。
FIFO、LIFO 在此仅控制显示。交易匹配、自动挑选卖出批次、任意精度累计仍待补齐。
[表达式](programs/ledger_lot_eval.py)覆盖隐藏标签后的合并。标签含孤立的
`}` 或 `]` 时仍有两条解析差异。批次注记、格式和精度差异归入复写。
[编译器第 23 组](compiler-gaps.md#第-23-组的最小复现)另有独立源码与对照。

## Ledger 交易配对

[交易配对](programs/ledger-matching.patch)在卖出时按账户、商品、批次和日期分配持仓，
同笔交易尚未入账的数量单独计算。fifo 和 lifo 在这里决定卖出成本。none 关闭自动配对。
[原版断言和策略边界](programs/ledger_matching.py)与[金额对照](programs/ledger_match_amounts.py)、
[脚本和回读](programs/ledger_match_sessions.py)分别保存回执。

与上一批相同的 248 条命令中，原有 164 条匹配保留，24 条交易配对由不支持转为匹配，
合计 188 条。仍有 31 条不支持、29 条结果不同。未支持项包括换算指令 C 和账户 value。
跨账户交易中，已抵消的批次在多商品余额中保留零数量，在形成多商品余额前抵消则省略。
脚本只处理 xact 子集，尚未覆盖任意报表命令。
这些差异归入复写。[编译器第 24 组](compiler-gaps.md#第-24-组的最小复现)
另有独立的双入口对照。
