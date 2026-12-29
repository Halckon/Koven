# V1 复写修复的回放

[本轮验收记录](../../docs/archive/specs/1424-v1-survey-repairs.md)列出原例、负控、已知差异及成本。
以下命令在仓库根目录执行。先设置 CLI 为候选 kovenc，FROZEN 为冻结版二进制，WORK 为独立目录。
目录中需要已有的上游工作副本与可执行文件，完整回执放在仓库外或 .local-artifacts。
不要把候选文件写入原验证分支。

[28 个目标核查表](coverage.md)按程序列出构建入口、宿主转接、上游验证及缺口。
[编译器问题优先级](compiler-gaps.md)列出主干复现、已恢复写法和绕路代价。
先用原版复现输入，再分别比较直接实现和转接实现的退出状态、两路输出与可见副作用。
记录不一致的最小输入和发生阶段。性能对照只纳入行为等价、宿主及构建参数可核对的组。

## 生成独立程序目录

程序基底固定为验证提交 1acda016f2784af1ed9c27faf22a32bf3b045143。浅克隆缺少该对象时可以先
获取验证分支的历史，或将另一个包含该提交的检出目录传给 --repository。每次生成使用新目录。stage.py 只从固定提交取出 bench/v1 与 scripts，
再应用 programs 下分别对应矩阵、队列和账本的源码差异，复制测试驱动。单独的模块缺少原项目的导入和同包声明。
program_costs.py 对组装后的完整网络、文本项目及单文件矩阵分别运行所有权影子对照，核对实际一致数并保留范围外函数。
仓库独立源码仍按原门禁验收。

```sh
git fetch origin feature/spec-1416-linux-validation
python3 bench/v1-repairs/stage.py "$WORK/replay"
p="$WORK/replay/bench/v1"
python3 bench/v1-repairs/recheck.py "$CLI" "$p" "$WORK/recheck.json"
python3 bench/v1-repairs/compare.py "$FROZEN" "$CLI" "$WORK/costs.json"
```

## minigrep 路径和 jq 程序名

复用 [Rust Book 驱动](rust_book.sh) 生成的原版和 `minigrep.book`，以及
[jq 文件对照](jq_files.sh)的原版、候选和 24 条 `jq_atom_checks.json` 回执。
`OUT` 指向该次 jq 输出目录，`JQ_REF` 指向固定的 jq 1.7.1。新回执路径须不存在。

```sh
python3 -B "$p/minigrep_paths.py" "$WORK/book-bin/minigrep" "$WORK/book-bin/book" "$WORK/paths.json"
python3 -B "$p/jq_program_name.py" "$JQ_REF" "$OUT/jq" "$OUT/receipts/jq_atom_checks.json" "$WORK/names.json"
```

- minigrep 仅在读取失败后回查。用零条上限识别目录，对路径缺失逐级枚举父目录。
  只有同名普通文件或特殊节点才确认为非目录。父目录超过 8,192 项、枚举失败和软链目标
  无法确认时保留原错误。目录与文件可能在两次查询间改变。24 条严格路径须匹配，
  另列 3 条文件别名和 6 条环境变量观察。后两组需读取 `exact`，不能只看驱动退出码。
- jq 用同一个显式程序名启动双方，核对进程名、完整错误正文、标准输出和退出码。
  [入口合同](../../docs/guide/13-program-runtime-standard-library.md#程序入口与共享所有权)
  不向 Koven 程序传入可执行文件名。候选固定打印 `jq`，原版打印实际传入的名字。
  `prefix_only` 单列有差异的结果。所有路径都使用宿主进程调用，没有修改候选的标准错误。

## 恢复、上游和性能

```sh
python3 "$p/wal_replay.py" "$WORK" "$CLI" --legacy
python3 "$p/ledger_cases.py" "$WORK" "$CLI"
python3 bench/v1-repairs/program_costs.py "$CLI" "$WORK/upstream" "$WORK/programs" --large
```

- 队列需要 upstream/beanstalkd 的固定版本 25085c5f 和其中已构建的 beanstalkd。
  加 --legacy 时还需要 extended/legacy-bin/real-1.4.6。只连接本机回环。写者各创建独立日志，
  两种读者先各自回放并更新，再交换读取器重启。错误注入只修改新副本。分配失败不等同写入期间断电。
- Ledger 用 upstream/ledger 的 81c26c7b 测试和 upstream/bin/ledger，原断言含未支持的用例。
  驱动把非通过、跳过、绝对路径转接分列；只要原套件有非通过项就退出 1。核对完成度时读取
  comparison.json，并按 cases.jsonl 的 id、命令、期望退出码及已通过输出哈希比较，不可把退出 1 一概解释成正常。
- PLB2 需要 upstream/plb2 的 1181b3b8、upstream/bin/matmul 和 clang。测试包括 17 种矩阵尺寸，
  每种先与原版 C 的每项数值比较，并核实原写法和分块写法的完整输出逐字节一致。--large 另跑一次默认
  1500 阶的中心值校验。队列在相同编译器上比较原始追加交换与直接槽位替换，检查 8192 个稳定编号及内容。
  各程序先预热，再交替计时，保留原始样本和噪声标记。

## v0.103 定位写与同步

默认 stage 逐组应用并校验 SPEC-1424、定位写与账本、汇率与估值三组源码。
--base-only 保留第一组，--before-fx 保留前两组。OLD_CLI 可以是 v0.102 的编译器。只比较应用改动时，两者均用 CLI。
以下命令的 WORK 取绝对路径，重跑请换空的结果目录。

```sh
python3 bench/v1-repairs/stage.py "$WORK/previous" --base-only
wal=bench/v1-repairs/wal
set -- --base "$WORK/previous/bench/v1" --candidate "$p" --compiler "$CLI" \
  --old-compiler "$OLD_CLI" --out "$WORK/wal"
python3 -B "$wal/probe.py" "$@"
python3 -B "$wal/timing.py" "$WORK"/wal/cost-*/receipt.json
python3 -B "$wal/replay.py" "$@" --scripts "$PWD/scripts" --work "$WORK" --legacy
```

没有 1.4.6 时去掉 --legacy，保留四对 v7 读写组合。省略 --work 将跳过全部上游检查。
回环测试包括新旧 Koven 交叉恢复、缺段和短段、预分配失败、错误同步路径、记录前缀写入中断及单字节发布失败。
所有写者均独占目录。新段写满后先同步文件和目录。每条记录先用无效长度 255 写入，再写回实际长度，
最后同步文件并应答。这能避免顺序写入中断后零填充被错误解释为删除。同步失败不会撤销已经写出的记录。
目录或段被外部替换不在合同内。未模拟掉电、设备写重排或并发写者。

每组从空目录开始，64 次插入及 64 次删除，原整段写、相同同步策略的整段写和定位写各三轮。
对照计数副本与正常程序的应答和完整 v7 段，只归一化经核对的出生时间。
分母为有效记录字节，含删除和记录头。分子为成功传给写接口的字节，含发布长度的 128 字节，
总量另含整段预分配。计时只用无计数的可执行文件，交错执行，预热后每组十轮，保留噪声标记。
该口径不能换算设备实际写入量或断电耐久性。

## WAL 延迟分解

使用同一个 CLI 运行上面的 probe.py 并保留 cost 目录下的源码和二进制。

```sh
python3 -B "$wal/latency.py" "$WORK"/wal/cost-*/receipt.json --compiler "$CLI" --out "$WORK/wal-latency"
```

整段写与定位写采用相同的同步顺序。每种段长测三批，每批预热后交替采集十对样本。
clean 运行无插桩程序，报告两者墙钟差的配对中位数。launch 只运行探针程序空入口。
profile 用单调时钟分开记录预分配、文件和目录同步、整写或定位写、发布字节与逐条同步。
每个样本为一个进程内 128 次操作，另存日志摘要及 P95。墙钟减 CPU 包括启动、等待和调度。
不能把分段测量当作无插桩程序的精确耗时分解，或从进程级 P95 推出单条请求的延迟。

## Ledger 原版全量及补充对照

在 WORK/upstream/ledger 使用 81c26c7b97cb511a5d274dd4017a289ef820877b 检出目录，
WORK/upstream/bin/ledger 使用同版本编译的原版。复用开头生成的 replay 目录和变量 p。
第二个目录保留上一版估值代码，二者使用相同编译器和测试驱动。

```sh
python3 -B bench/v1-repairs/stage.py "$WORK/before-fx" --before-fx
python3 -B bench/v1-repairs/ledger_delta.py "$WORK" "$CLI" "$WORK/before-fx/bench/v1" "$p" "$WORK/ledger-delta"
```

分别验收原项目的 baseline、regress、manual 共 9,936 个命令块。只在跨主机清单摘要中还原
上游展开的检出目录前缀。原命令、退出码、断言和逐项结果摘要不改。单独运行 ledger_cases.py 时
已有非通过项仍使驱动退出 1。增量验收拒绝清单漂移、未完成回执、超时、信号退出、
旧通过项变化、额外跳过和指定修复项未通过。未通过但行为发生变化的项目另列在 delta.json。
颜色、批次、UUID、账户改写、估值、跨币种对照及 7 条 CSV 路径重试与原版 9,936 项分开计数。

汇率对照也包含流水重估。固定批次、普通批次、反向交易和交易符号后的结算批次分别检查。
include_checks.py 另在临时目录对照实际文件名与诊断，覆盖 8 项上游对照和 9 项路径限制。
该实现要求目录与文件在读取期间稳定；不能把目录枚举当作防止并发替换文件的保证。

## 命令行与静态 HTTP 行为

沿用独立导出的 `$p`。设置 `GNU_WC` 指向 GNU coreutils 9.12 的 wc。
`UPSTREAM` 下需要 sbase 52f075d1 的 sbase/sort、Mongoose 96cb3f81 的 mongoose 源码目录
和对应 tutorials/http/http-server 的可执行文件 bin/mongoose。HTTP 检查需要本机回环端口。

```sh
"$CLI" build --project "$p/text/project.toml" --entry wc.run -o "$WORK/wc"
"$CLI" build --project "$p/text/project.toml" --entry linesort.run -o "$WORK/sort"
"$CLI" build --project "$p/network/project.toml" --entry server.run -o "$WORK/service"
python3 -B "$p/wc_command_checks.py" "$GNU_WC" "$WORK/wc" "$WORK/wc-commands.json"
python3 -B "$p/wc_checks.py" "$WORK/wc"
python3 -B "$p/sort_numeric_checks.py" "$WORK/sort" "$UPSTREAM/sbase/sort"
cc -std=c11 -I "$UPSTREAM/sbase" bench/v1-repairs/sort_representative.c -o "$WORK/host-sort"
python3 -B "$p/sort_representative_checks.py" "$UPSTREAM/sbase/sort" "$WORK/sort" "$WORK/host-sort" "$WORK/representatives.json"
python3 -B "$p/http_checks.py" "$WORK/service" "$UPSTREAM/bin/mongoose"
python3 -B "$p/http_mime_checks.py" "$WORK/service" "$UPSTREAM"
```

wc 驱动固定 C locale 和 argv[0]，记录参数、输入摘要、提示参数及两路输出。
十组普通文件从偏移零开始，分别直测及加 `--regular-stdin`。直测有差异时仅允许与同内容的 GNU 管道结果完全一致。
sort 同时核对原版和独立期望值。Mongoose 静态类型组关闭 SSI，使用原版内置扩展名表及四份测试文件，
比较状态、类型、编码、长度、范围与正文。均不计时。

同键代表行另计。对 `-nu` 的 52 个全等键样本，先要求输出恰好一条输入行，再将
原版的选择与使用相同元素布局的宿主 `qsort` 对照。复写稳定保留首行。
`exact` 单独记录两边是否选中同一行。不能把宿主对相等元素的排列推广为语言规则，
也不能把键值相同当作输出字节相同。

## 定向复跑 Ledger 与 wc

复用上述 WORK、CLI 和已固定版本的 Ledger 上游目录。日常报表改动只运行以下命令。
默认 stage 生成更新程序，--before-reports 生成 #997 的程序。每次使用新的输出目录。

```sh
python3 -B bench/v1-repairs/stage.py "$WORK/previous" --before-reports
python3 -B bench/v1-repairs/stage.py "$WORK/current"
python3 -B bench/v1-repairs/ledger_delta.py --reports "$WORK" "$CLI" \
    "$WORK/previous/bench/v1" "$WORK/current/bench/v1" "$WORK/reports"
for version in previous current; do
    "$CLI" build --project "$WORK/$version/bench/v1/text/project.toml" \
        --entry wc.run -o "$WORK/$version-wc"
done
python3 -B bench/v1-repairs/programs/wc_checks.py "$WORK/current-wc" --previous "$WORK/previous-wc"
```

报表模式固定原版 211 条命令、#997 在两端一致的 116 条通过记录与累计新增的 36 项。
原始退出状态和输出仍逐条比较，另验颜色、批次、UUID 与 849 次汇率和报表对照。
零成本批次和未定价持仓分别验证，首次报价使用 --now 固定报告日。绘图对照以原版
-j 和 -J 为准，另核对复写的长选项别名。借贷分列折叠的单币种金额条件按上游
对借贷两栏的筛选顺序执行。日期分隔符不影响批次匹配，缺年样本使用显式 --now。
另验 14 个无效日期的退出码、空标准输出与错误类别。
另跑 69 项配平、赋值和诊断检查，其中 4 项只要求拒绝行为、标准输出及错误类别一致。
重估行按组计算，隐藏普通分录时仍计入滚动余额。宽松赋值目前只覆盖同组同币种、
没有省略金额、批次或交易价格的简单赋值。
方括号虚拟分录按结算商品和批次配平。另验 8 项手写对手分录的接受和拒绝行为，
拒绝时只核对退出码、空标准输出和错误类别，诊断布局和批次标注仍有差异。
固定集合有 152 项通过、37 项输出不同、22 项未支持。相对 9c32ca977 新增 3 条期间报表
和 5 条按分录日期投影的命令。跨币种成本推算按真实组与方括号组分开检查，保留显式零金额的币种。
以下命令另选 74 条成本及 3314 相关原版命令，和 211 条有交集。存在未匹配项时驱动退出 1，
先核对 cases.jsonl 的数量、分类和原通过记录，再判断是否有回退。

```sh
python3 -B "$p/ledger_cases.py" "$WORK" "$CLI" \
  --select='regress/(3314[^/ ]*|xact-price-inference-[^/ ]*|1130)\.test |\b(?:bal|balance)\b.*(?:--basis|-B\b)'
```

其中 opt-exchange.test 第 103、136 行的多目标换汇输出有变化，仍未对齐上游。
不传 --reports 会进入 9,936 条的完整模式。wc 使用 GNU coreutils 9.12 的 30+3 条 UTF-8
定向样本、36 条字节扫描边界及 1 条多文件用例。与 #997 另核对 39 条字节和解码边界，
37 条保持原样，两个原始字节流中的 0xA0 使单词数由 1 变为 2。有相同版本的 GNU wc 和
en_US.UTF-8 时，可使用 wc_checks.py /path/to/wc --gnu 复核样本。

## 定向复跑标准流

```sh
python3 -B bench/v1-repairs/stage.py "$WORK/streams"
python3 -B "$WORK/streams/bench/v1/byte_replay.py" "$CLI" "$WORK/byte-out"
```

只构建 sort、tsort、GoAWK、minigzip、pigz、unpigz 六个入口。运行后核对
bytes.json 和 receipts.json。上游程序齐备时，给第二条命令追加
`--upstream "$WORK/upstream"`，额外执行 560 次 Unicode 与正则对照与双向压缩管线，并核对内置样本。
参考可执行文件位于上游目录的 sbase/sort、sbase/tsort、bin/goawk、bin/minigzip 和 pigz/pigz。
GoAWK 对照包括 250 次正常输出和文件转接，以及 310 次错误退出。动态正则在匹配前校验
UTF-8，保留合法替换字符、单字节分隔和已输出的字节。原版使用 Go 1.27.3。
在导出目录的 text 下运行 go run gen_printable.go 可重新生成 src/runes/printable.ko 对应的区间表。
未指定上游时使用定向预期和 Python gzip 解压校验，回执中 upstream 为 false。

## 静态文件条件请求与范围

从已组装的程序目录编译服务，在 127.0.0.1 上与 Mongoose 96cb3f81d 的
tutorials/http/http-server 示例对照。各自使用服务端返回的 ETag。

```sh
"$CLI" build --project "$p/network/project.toml" --entry server.run -o "$WORK/static-server"
python3 -B "$p/http_checks.py" "$WORK/static-server" "$WORK/upstream/bin/mongoose"
```

32 个样本覆盖 GET、HEAD、范围解析、64 位边界、条件优先级和空白字符。
V1 缺少文件修改时间接口，内容未变而修改时间变动时，原版会更新 ETag，复写仍保留旧值。

## 容器遍历缺口

```sh
python3 -B bench/v1-repairs/iteration_probe.py "$CLI" "$WORK/iteration.json"
```

回执按容器、写法、单文件或项目入口分列 check 与 build。已知的 UnsupportedNode 以失败记录，
脚本允许这些样例将来成功构建并打印 3。脚本成功仅表示观测完整，须检查 failure 字段和构建退出码。

## 二进制流与静态服务

复用上文的 p 与 CLI，UP 指向上游工作目录，OUT 指向空目录，均用绝对路径。bbolt 固定
eeed89ec，Go 1.27.3。KISS FFT 固定 de93ec32，使用 float 版本的 fftutil 和原版 testkiss.py，
运行该脚本的 Python 需有 NumPy。Mongoose 固定 96cb3f81。网络请求限本机回环。

```sh
"$CLI" build --project "$p/storage/project.toml" --entry bolt.info -o "$OUT/bbolt"
(cd "$UP/bbolt" && go build -mod=readonly -o "$OUT/create" "$p/fixtures/bbolt/create.go")
python3 -B "$p/bolt_byte_checks.py" "$OUT/bbolt" "$UP/bin/bbolt" "$OUT/create"
python3 -B "$p/bolt_upstream.py" "$UP/bbolt" "$OUT/bbolt" "$OUT/bolt-upstream.json"
for check in bolt_option_checks bolt_option_guards; do
    python3 -B "$p/$check.py" "$OUT/bbolt" "$UP/bin/bbolt" "$OUT/create" > "$OUT/$check.json" || exit 1
done

"$CLI" build "$p/fft.ko" -o "$OUT/fft"
python3 -B "$p/fft_checks.py" "$OUT/fft" "$UP/bin/fftutil" "$OUT/fft.json"
python3 -B "$p/fft_upstream.py" "$UP/kissfft/test/testkiss.py" "$UP/bin/fftutil" "$OUT/fft" "$OUT/testkiss.json"

"$CLI" build --project "$p/network/project.toml" --entry server.run -o "$OUT/service"
for check in http_schedule slow_http http_checks; do
    python3 -B "$p/$check.py" "$OUT/service" "$UP/bin/mongoose" || exit 1
done
```

bbolt 以 4096 和 16384 字节页分别检查 38 个只读查询。keys 的短格式、布尔值与
双短横线后的桶名和键名直接对照原版。每种页尺寸另查 145 项拒绝和文件保护，
其中 79 项要求原版拒绝相应选项，其他检查本地扩展的目标路径。拒绝时核对原因与文件，
不要求复刻 Cobra 的整段帮助。另查 -f= 的错误参数。未扩展到事务或并发写入。

bbolt 的 --bytes-to 和 FFT 文件输出均要求私有目录和新文件名。为避免大小写或 Unicode
等价名命中悬空链接，直接父目录含其他符号链接时也会拒绝。V1 缺少原子排他创建，无法保证
检查和写入之间没有外部替换。FFT 保留有限小端 binary32 和 64 MiB 输入、输出上限。

## 搜索、CSV 与分录日估值

沿用上述 p、CLI、WORK 和 OUT。UP 是 WORK 下的 upstream，放置固定上游及其 bin 目录。
ripgrep 669cb4c7、xsv 2b4cbaa0 分别用 cargo test --locked --no-run 构建 integration、
tests 测试目标，测试可执行文件路径分别为 RG_TEST、XSV_TEST。驱动在隔离目录运行原有测试，
核对 Rust 用例名清单、退出码和结果。xsv 的 QuickCheck 每个属性要求通过 100 次，
两侧使用上游各自的随机输入。原始字节对照使用同一批确定输入。

```sh
"$CLI" build --project "$p/project.toml" --entry rg.run -o "$OUT/rg"
"$CLI" build --project "$p/text/project.toml" --entry csvtool.run -o "$OUT/xsv"
python3 -B "$p/rg_byte_checks.py" "$OUT/rg" "$UP/bin/rg" "$OUT/rg-bytes.json"
python3 -B "$p/rg_unicode_checks.py" "$OUT/rg" "$UP/bin/rg"
python3 -B "$p/xsv_order_search.py" "$OUT/xsv" "$UP/bin/xsv"
python3 -B "$p/xsv_byte_checks.py" "$OUT/xsv" "$UP/bin/xsv"
python3 -B bench/v1-repairs/rust_text.py rg "$RG_TEST" "$UP/bin/rg" "$OUT/rg" "$OUT/rg-upstream.json"
python3 -B bench/v1-repairs/rust_text.py xsv "$XSV_TEST" "$UP/bin/xsv" "$OUT/xsv" "$OUT/xsv-upstream.json"
python3 -B bench/v1-repairs/posting_reports.py "$WORK" "$CLI" "$p" "$OUT/ledger"
```

macOS 的 json::notutf8 由上游提前返回。Linux 上若文件名包含非法 UTF-8，Directory.list
会拒绝枚举，运行原测试的结果需要单列。文件内容含非法字节另有正常路径名对照。
xsv 选择 count、select、slice、fmt、fixlengths、sort 和 search 七组上游测试。
Ledger 在固定的 211 条报表外，再从原版读取 132 条不重叠的断言，同时核对上游和复写程序。
另有 138 条分录日估值对照与排序、汇率、舍入和时间单位对照。驱动在报告中单列失败和未支持，
并逐项校验旧版已通过的退出码、标准输出与标准错误摘要。

性能对照用 PREVIOUS 指向相同编译器从 75a484d18 回放得到的 xsv 和 ledger。
CURRENT 中的 xsv 来自上面的 OUT，ledger 使用 posting_reports.py 所打印的 ledger-suite 目录中的
同名可执行文件。两组都按原程序名存放。只有输出一致的输入与实现组合才可计时。

```sh
python3 -B bench/v1-repairs/record_costs.py --reports "$p" "$UP" "$PREVIOUS" "$CURRENT" "$WORK/report-costs"
```

### Ledger 独立表达式

在新的回放目录中构建一次，两个脚本共用同一个可执行文件。上游固定为 Ledger 81c26c7b。

```sh
up="$WORK/upstream"
"$CLI" build --project "$p/text/project.toml" --entry ledger.run -o "$WORK/eval-ledger"
python3 -B "$p/ledger_eval_checks.py" "$up/ledger" "$up/bin/ledger" "$WORK/eval-ledger" "$WORK/eval.json"
python3 -B "$p/ledger_eval_variants.py" "$up/bin/ledger" "$WORK/eval-ledger" "$WORK/variants.json"
python3 -B bench/v1-repairs/conditional_exit.py "$CLI" "$WORK/eval-probes.json" --ledger
```

- 原测按文件和断言结束行定位，固定 1,069 条清单。使用上游读取器和断言，不启动 shell。
  1,040 条对照退出状态、标准输出、标准错误和原断言结果。29 条涉及管道、重定向、
  显式文件、改变行情或打印等操作，保留排除原因。门禁锁定逐条匹配和差异类型，
  返回成功只证明该集合未漂移。新增匹配要逐项检查后更新摘要。
- 算术复用报表的分数运算。无币种标量保留约分后的分子分母和显示精度，显示时才舍入。
  中间量受 Long 和检查乘法限制，十进制字面量有效小数最多 18 位，显示精度最多 4,096 位。
  带币种的乘除仍回到十亿分之一单位。复合结果按表达式环境保存分量，增加键、字符串和容器分配。
  原版任意精度数、全部函数和完整脚本语言仍未覆盖。
- lowering/detail.ko 将条件产生的文本写到标准错误，直接写法前端通过，原生构建报 InvalidModel。
  detail_alt.ko 把写入和失败退出移入独立函数，保留两条错误路径的输出，增加一次源码级调用。
  lowering/loop.ko 的常量真循环内已返回，前端仍报 L0088。loop_alt.ko 改为跳出后显式返回。
  按 Guide 第 6 章，loop_direct.ko 使用无可达 break 的 loop，编译器可证明末尾不可达。
  这里记录控制流写法差异，不计为编译器故障。两组都检查单文件和项目入口，能构建则验证运行。

### Ledger 自定义函数与作用域

复用独立表达式一节的命令，再运行以下定向对照。

```sh
python3 -B "$p/ledger_call_checks.py" "$up/bin/ledger" "$WORK/eval-ledger" "$WORK/calls.json"
python3 -B bench/v1-repairs/book_probes.py "$CLI" "$WORK/ledger-probes.json" --ledger
```

- 独立 eval 为预命令，不加载 -f 账簿。account 的正则可以匹配空名根账户。
  这项验证不代表报表中的账户成员查询、别名和多账簿均已等价。
- 自定义函数和 Lambda 保存形参与未求值的函数体。调用先在调用方求实参，
  再按参数、局部和调用方的顺序解析绑定。按函数定义隔离自引用累加值。
  只有字面逗号列表拆为参数，已经算出的序列仍是一个参数。普通递归表达式深度至多 80，
  单次求值最多 4,096 次函数调用。重扫函数体、参数键和保留的局部值会增加时间与内存。
- 单独区分整数转换、金额、布尔、日期及序列。语法检查在短路求值前执行。
  未实现完整语法树、所有错误位置、所有运算符组合或任意精度数。
- 遍历选项时把 Map 字段传给只读辅助函数，避开直接遍历字段的 UnsupportedNode，
  无须克隆整张表。错误输出前的相邻条件字符串赋值可触发 InvalidModel，
  改为在各分支内赋值。lowering/assign_exit.ko 和 assign_exit_alt.ko 只差一行，
  按源码正常运行时应退出 1，测试还检查三个输入分支和两条输出流。未做性能计时。

### Ledger 表达式定位与附加原测

复用前两节构建的程序和上游。下列第一条命令只运行原 1,069 条清单中单列的 29 项。

```sh
python3 -B "$p/ledger_eval_checks.py" --extra "$up/ledger" "$up/bin/ledger" "$WORK/eval-ledger" "$WORK/session.json"
python3 -B "$p/ledger_context_checks.py" "$up/bin/ledger" "$WORK/eval-ledger" "$WORK/context.json"
```

- 上游读取器保留原断言。每条命令在临时目录中分别运行，按白名单处理文件、cat -v 和末行筛选。
  原始退出码、双流摘要、过滤后的退出码与双流摘要分别核对。仅对上游那条双引号报价命令
  还原位置参数展开，实际参数为 00，另两条单引号仍为 $200。回执同时保留原文与实参。
- 577 条派生对照独立计数。按求值路径定位同文分支，渲染出错节点和调用链，
  以 UTF-8 字节计量标记。显式栈只处理长数值加减乘、括号及顶层列表和语句。
  首遍核对深度，次遍计算，其他形式沿用递归求值器。表达式树与括号深度上限分别为 1,024 和 128。
- print 逐项输出，后续参数失败也保留已写内容。报价只覆盖本次 eval 的直接报价，
  同刻覆盖，按时间选择不晚于查询时刻的最近值。不包含跨商品推导或账簿持久化。
- 直接解构遍历 inout Map 在生成本机代码时返回 UnsupportedNode。ledger-probes 下
  direct/quote_slot.ko 和 alternative/quote_slot.ko 用单文件与项目两种入口复验。
  实现把读操作移到只读借用函数，保留外层写入。每次查询仍需扫描环境，无整表复制。
  调用上下文需要额外保留参数状态，失败时重扫表达式。未计时。

### Ledger 会话、批次与金额比较

复用上节的原版和候选程序。每个输入单独启动进程，比较退出码、标准输出和错误流。
固定上游为 Ledger `81c26c7b`，使用空标准输入、80 列、C locale 和 America/Chicago 时区。
驱动拒绝重复参数、与前批 602 条调用组重叠的参数及上游摘要变化。

```sh
python3 -B "$p/ledger_session_checks.py" "$up/bin/ledger" "$WORK/eval-ledger" "$WORK/bindings.json"
```

- 903 条派生用例独立计数。顶层 `f`、`file` 等会话名称优先，形参仍能遮盖裸名。
  `options.file` 显式读取会话选项。`eval` 保存最近的文件参数拼写，不据此打开文件。
  顶层文件名与字符串字面量的拼接在每次读取时展开。含任意副作用的赋值仍有差异。
- 括号包裹的逗号参数按需读取，作为一个值传入的序列另行处理。
  不同商品按符号排序，同商品有批次时先比较价格、日期、标签与固定价标志。
  无商品的比较按数量进行。这里不做市场折算。
- `str` 与 `to_string` 保留批次，直接输出与 `strip`、`scrub` 按批次显示开关筛选。
  批次注解跟随金额在变量和参数间传递。错误和闭包显示从源码读取数字，
  以免提前求值未选中的高精度字面量。实际金额运算仍受十亿分之一的定点精度限制。
- 对 `lot_price(null)`、`lot_date(null)`、`lot_tag(null)` 只检查候选能否安全拒绝。
  固定原版曾异常终止，这三项不进入上面的对照数。已求值的序列作为批次实参时，
  原版可能抛出变体访问错误，候选以不支持退出，错误文本尚未对齐。

### Ledger 终值、精度和预测截止

posting_reports.py 以 202 个已通过的退出码与双流摘要为基线，另要求 ADDED 中九条命令通过。
terminal_checks.py 的 1,213 条对照包含从原版夹具派生的命令，不加入 211 或 132 的原版计数。
另核对 9 个明确拒绝的输入，包含循环与不支持的商品表达式。只覆盖字面金额及转发日期和
目标的单目标 market 调用。--current 的确定性回放使用 --now，未指定时按 UTC 取日。

使用同一 CLI 分别构建 eb0f8e828 与当前的 ledger，OLD 和 NEW 为两个可执行文件所在目录。
UP 是含 bin/ledger 与 ledger 源码的上游目录。本组复用已有的跨币种排序与流水输入，
新增 64 笔买入的终值与预测，以及 128 笔中按当日截止筛选 Broker 的流水。
预检逐项比对状态和双流，旧版不等价时保留差异摘要并排除该项的旧版计时。
每批剔除预热，按三方交错顺序各取 12 个有效样本，保留两批的墙钟、CPU、峰值常驻内存与噪声。

```sh
python3 -B bench/v1-repairs/record_costs.py --terminal "$p" "$UP" "$OLD" "$NEW" "$WORK/ledger-costs"
```

### 期间汇总与 GoAWK 诊断

posting_reports.py 同时调用 period_checks.py，包含零行情后恢复、再次交易和首报价的 186 项对照。按原始账本和完整参数去重，覆盖短选项合写、
期间截止与窗口、账户深度、虚实分录、折叠金额筛选、成本换汇与乱序登记。
原版补充测试通过固定的 Ledger 测试读取器核对，账户名冲突的两条断言需使用原始输入文件和
固定的 cat -v 输出过滤器，两侧另比对过滤前的字节摘要。

以下命令使用 Go 1.27.3，UP 下应有 goawk 的 3ac14d1f 源码及 bin/goawk。
在临时目录复制并编译上游未修改的 goawk_test.go，选择 26 条 CLI 子测试，含 6 条 -E 原例。
上游 TestMain 会自行构建并覆盖传入的可执行文件。借其 -goexe 参数禁止这个重复构建，
两侧分别传入待测程序。另用 39 条原始字节对照覆盖换行、制表符、UTF-8 错误位置和错误流。
OLD 是用同一 CLI 从 c9b42f4e1 导出并构建的目录，NEW 放入当前 ledger、goawk。
未通过输出预检的旧复写不参与该项计时。

```sh
entry=goawk.run
if [ "$(uname -s)" = Darwin ]; then entry=goawk.runDarwin; fi
"$CLI" build --project "$p/text/project.toml" --entry "$entry" -o "$NEW/goawk"
python3 -B "$p/unicode_checks.py" "$NEW/goawk" "$UP/bin/goawk"
python3 -B "$p/awk_cli_upstream.py" "$UP/goawk" "$UP/bin/goawk" "$NEW/goawk" "$OUT/awk-cli.json"
python3 -B bench/v1-repairs/record_costs.py --period "$p" "$UP" "$OLD" "$NEW" "$WORK/period-costs"
```

### Ledger 历史结算与匿名数字报表

使用同一个 posting_reports.py 入口。只检查指定原例与派生用例，不覆盖全部流水选项。

- 多币种收益保留原始成本币种。同日报价按出现顺序取值，先累加精确余额，
  再决定重估行是否占用显示窗口。内联单一兑换目标在截止日生效，不提前套用批次价格。
  不同批次净数量抵消时仍可能省略零重估行，倒序跨组持仓及复杂目标组合仍有差异。
- 市场余额的 -t 与 --amount 共用已有表达式求值。裸 amount 沿用默认成本。
  按分录日求值的 market 只支持当前商品、日期和兑换目标。平均及偏差能识别未改变
  数量的金额引用，其他表达式叠加汇总仍有差异。
- ledger_settlement_checks.py 分开核对精确输出与范围拒绝。未指定结算精度时，
  仅对孤立的整数数量和隐含对手分录保留原始报价的系数与分母。查询仅支持单一商品相等条件。
  直接结算中低于报价精度的值、重复结算币种或跨报价链等情形可能明确拒绝。
  十亿分之一的常规累计器未扩展为任意精度。
- anonymous_checks.py 核对 --anon 数值余额。进入普通解析前去掉收款人、
  账户原名与备注，商品按首次出现重标。只允许有限的数字格式和简单账本。
  不输出随机化账户名，不用于发布脱敏账簿。原版匿名排序有多种有效顺序时，
  分开验证行集合、总计及复写输出稳定性。拒绝路径单列。
- book_probes.py --ledger 增加直接遍历 Map 字段、借用别名、普通参数三种写法。
  主干 a7bb50f6a 上前两种能检查，构建报 UnsupportedNode。将字段借给只读辅助函数后
  可打印 ab，避免复制容器。匿名报表和宽精度检查均以参数方式遍历选项。

### GoAWK 脚本参数和文件输入

在上述 GoAWK 构建和上游 CLI 检查后，使用相同的 p、UP、NEW、OUT 运行。

```sh
for name in operands input_checks file_guards abort_checks; do
    python3 -B "$p/awk_$name.py" "$UP/bin/goawk" "$NEW/goawk" "$OUT/$name.json"
done
```

- -E 读取脚本后停止解析选项，后续 name=value 作为文件名。读取时取当前 ARGV，
  允许脚本改写参数。39 条参数对照和 208 条输入对照检查退出码、双流及适用的文件内容。
  目录打开后读取失败与文件未找到分开处理。主输入和重定向分别检查 RT、重复读取及 close。
- 18 条本地保护单列。只在隔离目录操作测试文件。主输入和显式重定向读取超过 64 MiB 的
  文件立即终止，禁止误走会覆盖输入的脚本分支，核对全文件摘要。上游能读取并成功退出。
  复写仍按文件缓冲，临时标记让同名输入看到尚未刷出的空文件。未对齐缓冲区溢出时间、
  路径别名或其他进程观察结果。
- abort_checks 固定 89 条。12 条父目录对照、15 条运行错误、50 条路径占用及尾斜杠、
  12 条中间路径含冗余分量的中止对照。分开记录退出、双流和全部文件。明确缺失的普通路径
  仍会提交此前输出。遇到普通文件占据父路径立即停止，避免执行后续 close。
  对异常中止保留未刷文件的初始状态，即使原版已截断文件。路径歧义、链接与并发更名
  仍有边界。Linux 使用 goawk.run，macOS 使用 goawk.runDarwin。
  创建末尾带斜杠的文件时，Linux 可能先报「是目录」，macOS 则区分末级缺失和非目录。
- Directory.list 的 NotFound 同时覆盖父组件缺失与类型不符。逐层回查每层最多 8,192 项，
  同名时核对待写路径，不跨链接化简 ..。buildString 直接遍历 parts.success 会在生成
  本机代码时报 UnsupportedNode。先绑定局部变量再遍历，不需要另建列表。
- 使用 book_probes.py "$CLI" "$OUT/goawk-probes.json" --goawk 核对短路条件。
  对两种入口分别检查 Result。主干上，稳定局部量或参数在 is Ok 的短路或右侧
  读取 error 会报 L0113。局部量可先在 Ok 时返回，再读取 error。参数拆分后仍报错，
  可改用正向 is Err 与短路且，或穷尽 when。该现象去掉目录操作也可复现。

### 单位换算、正则与编译器绕路

先复写原程序，再用相同输入核对退出码和双流。上游测试、派生对照和宿主转接分别计数。
只有行为一致的实现才比较成本。期间报告现有 928 条派生对照，包含混合批次的绘图及重估。
终值测试还覆盖 C 单位换算与 P 行情并存、分数换算和多跳换回原币。

NEW 中放入上述方法构建的 goawk、jq、rg、xsv。JQ_SRC 指向下文的 jq 1.7.1 源码。
生成器使用 Go 1.27.3。脚本固定上游版本，独立运行原版与复写版，分别校验原版自带预期和输出。

```sh
(cd "$p/text" && go run gen_awk_properties.go > "$OUT/properties.ko" && cmp src/goawk/properties.ko "$OUT/properties.ko")
python3 -B "$p/awk_property_checks.py" "$NEW/goawk" "$UP/bin/goawk"
python3 -B "$p/pattern_upstream.py" goawk "$UP/goawk" "$UP/bin/goawk" "$NEW/goawk" "$OUT/original-goawk.json"
python3 -B "$p/pattern_upstream.py" jq "$JQ_SRC" "$UP/bin/jq" "$NEW/jq" "$OUT/original-jq.json"
python3 -B "$p/jq_escape_checks.py" "$UP/bin/jq" "$NEW/jq"
python3 -B "$p/jq_chain_checks.py" "$UP/bin/jq" "$NEW/jq"
for app in goawk jq xsv rg; do
    python3 -B "$p/pattern_ranges.py" "$app" "$UP/bin/$app" "$NEW/$app"
done
python3 -B bench/v1-repairs/map_key_probe.py "$CLI" "$WORK/map-keys"
```

map_key_probe.py 默认只做单文件和项目的 check、build 与运行，保留源码及 checks.json。
Ledger 中 table.requireValue(a.next) 先用 borrow val key = a.next 绑定即可避免显式复制。
另一组 make().n.toString() 可先绑定返回值。探针允许未来编译器接受直接写法，并要求运行结果仍为 3。
仅在需要对比借用与 clone 两种可运行替代写法时加 --measure。直接写法无法构建时没有耗时基线。

## 输入消费、字节直出与零报价

cat 使用 sbase 52f075d1 的 cat。全部对照均直接向进程传入原命令与输入，
不使用 --bytes-to 或宿主转接。jq 用下面的 1.7.1 及原始脚本，另验 IN、单值参数、limit、
repeat 和 range 的消费顺序。读取剩余输入，区分结果相同但提前消费的情形。
上面的 posting_reports.py 同时核对零价、缺价、首次报价、恢复非零价与持仓抵销。

```sh
"$CLI" build "$p/cat.ko" -o "$OUT/cat"
python3 -B "$p/cat_checks.py" "$OUT/cat" "$UP/sbase/cat"
entry=jq.run
if [ "$(uname -s)" = Darwin ]; then entry=jq.runDarwin; fi
"$CLI" build --project "$p/text/project.toml" --entry "$entry" -o "$OUT/jq"
python3 -B "$p/jq_input_checks.py" "$OUT/jq" "$UP/bin/jq"
```

下面的 PREVIOUS 使用同一编译器构建 ace1d7c7b 回放的三个程序。CURRENT 中保留同名 cat、
jq 和 ledger，最后一个来自上面的 ledger-suite 目录。上游、前版与当前版本先比较退出码和
两个标准流，前版不同的组合只记录差异。两批计时含进程启动、文件读取与输出。

```sh
python3 -B bench/v1-repairs/record_costs.py --inputs "$p" "$UP" "$PREVIOUS" "$CURRENT" "$WORK/input-costs"
```

## 字节匹配、原始记录和 LevelDB

沿用上面的目录和 rg 构建命令。jq 使用 1.7.1 发布包，JQ_TESTS 指向 71c2ab50 的 tests，
用例脚本和夹具按摘要固定。LevelDB 29465588 用 CMake 关闭测试、基准和可选外部库，
静态库与 leveldbutil 来自同一构建。每次使用新的输出目录。

```sh
entry=jq.run
if [ "$(uname -s)" = Darwin ]; then entry=jq.runDarwin; fi
"$CLI" build --project "$p/text/project.toml" --entry "$entry" -o "$OUT/jq"
"$CLI" build --project "$p/storage/project.toml" --entry logfile.dump -o "$OUT/leveldb"
c++ -std=c++17 -fno-rtti -fno-exceptions -I"$UP/leveldb/include" \
  bench/v1-repairs/level_fixture.cc "$UP/level-build/libleveldb.a" -pthread -o "$OUT/create"
python3 -B "$p/level_checks.py" "$OUT/leveldb" "$UP/level-build/leveldbutil" --create "$OUT/create"
python3 -B "$p/rg_mode_checks.py" "$OUT/rg" "$UP/bin/rg"
python3 -B "$p/jq_raw_checks.py" "$OUT/jq" "$UP/bin/jq"
python3 -B "$p/jq_raw_upstream.py" "$JQ_TESTS/shtest" "$UP/bin/jq" "$OUT/jq"
python3 -B "$p/jq_raw_upstream.py" "$JQ_TESTS/shtest" "$UP/bin/jq" "$OUT/jq" --host=adapted
```

jq 的 29 组选段按原 shell 断言、实际调用次数和每次退出码核对。另 8 组依赖环境变量、
终端和区域设置。单独将 --host=adapted 换成 --host=raw 可复现缺口，差异会返回 1。
适配模式通过现有 --host-* 参数传递宿主信息。缺少非英语 UTF-8 区域时该组明确标记跳过。
LevelDB 的只读输出对照要求候选报告写失败，上游可能忽略此错误。

### LevelDB 批次日志互操作

使用上述导出的 p 和绝对路径。UP 下的 leveldb 固定为 29465588，GT 为该提交
third_party/googletest 对应的独立干净检出 a35bc769。从干净源码新建构建目录，避免混用旧库。

```sh
cmake -S "$UP/leveldb" -B "$UP/level-build" -DCMAKE_BUILD_TYPE=Release \
  -DLEVELDB_BUILD_TESTS=OFF -DLEVELDB_BUILD_BENCHMARKS=OFF \
  -DHAVE_SNAPPY=OFF -DHAVE_ZSTD=OFF -DHAVE_CRC32C=OFF -DHAVE_TCMALLOC=OFF
cmake --build "$UP/level-build" --target leveldbutil
K="$CLI" P="$p" UP="$UP" GT="$GT" OUT="$WORK/level-run" bash bench/v1-repairs/leveldb/run.sh
```

脚本构建四个 Koven 入口，核对原版写入、dump、目录快照与两次数据库重开，另用原版 C++ 测试
验证参照库。所有数据库都在新建的私有目录内。C++ 的 read 也可能改写数据库。
receipts 中保留输入、输出、可执行文件摘要和编译器探针结果。

- logfile.write 接受脚本文件和新日志路径。每行 P61=ff 表示写入，D61 表示删除，
  键值为十六进制，空行分批，序列号从 1 开始。只用于独占临时目录，禁止并发写入。
  无原子排他创建保证，未对活动数据库追加、加锁或同步落盘。
- logfile.restore 接受同库的一份或多份静态 WAL。按全局序列号拒绝相互冲突的操作，
  保留墓碑，按原始键字节排序，输出小写十六进制键值对。仅忽略可能成立的残缺尾批，
  在发现损坏时不输出已读键值。恢复不合并 SST、清单或其他数据库状态。
- `logfile.snapshot` 读取使用默认字节比较器的已关闭数据库目录。仅使用静止的独占副本。
  先列出目录，检查 CURRENT 指向的清单，再按清单选择存活的 .ldb 或旧式 .sst 和需要重放的日志。
  输出格式与 restore 相同。输入文件解码完成前不打印键值。日志末尾可能成立的残缺记录按上游规则忽略。
  不通过 LOCK 锁定数据库，无法防止并发替换文件。目录限 8192 项，每个文件限 64 MiB。
- 写入脚本、生成日志和每份输入日志各限 64 MiB。完整读入、十六进制转换及保留所有
  已见序列会增加内存开销。单独执行 book_probes.py 加 --leveldb 可检查字段借用绕路。

单独复跑目录读取时，`DB_COPY` 指向已关闭的数据库副本，`WORK` 是新建的临时目录。

```sh
"$CLI" build --project "$p/storage/project.toml" --entry logfile.snapshot -o "$WORK/snapshot"
"$WORK/snapshot" "$DB_COPY"
python3 -B "$p/level_directory.py" "$WORK/snapshot" "$WORK/manifest.json"
python3 -B bench/v1-repairs/book_probes.py "$CLI" "$WORK/nested.json" --nested
```

[目录对照](programs/level_db_checks.py)用原版迭代器读取另一份副本，检查输出字节及 Koven 输入目录的文件状态。
[表文件检查](programs/level_table_checks.py)覆盖 Bloom、多块、旧后缀、合成 Snappy、内部键序与损坏块。
过滤器按范围和校验和检查，不解释其策略。此批未验证 Zstd 表或任意自定义表格式。

性能对照的 PREVIOUS 指向同一编译器构建的 165e58fba 回放二进制目录，文件名和 OUT 一致。
每个组合在各批次先预热一次，再按现有基准的轮数交错运行。只有退出码和两个标准流
均与原版一致的版本参与计时。输入摘要、未计时原因、各轮记录及噪声标记留在输出目录。

```sh
python3 -B bench/v1-repairs/record_costs.py "$p" "$UP" "$PREVIOUS" "$OUT" "$WORK/record-costs"
```

## 同批三方性能对照

WORK、CLI 和 PNG_BUILD 均使用绝对路径。以下三组沿用 bench_run 的独立进程和 bench_compare 的统计规则。每组两批，每个组合每批预热
一次，正式十二轮，轮换全部六种执行顺序。记录输入、输出和程序摘要，墙钟、CPU 与峰值 RSS
分别汇总。样本统计保留中位数、MAD、极值与噪声，预热不入统计。原始字节按十进制 MB/s
报告，包含进程启动、读写和退出。不要在另一个构建或基准占用机器时采样。

分别回答三个问题。上游和当前版对照衡量实际 CLI 成本。同布局和同分块对照减少算法差异。
同一编译器构建的新旧复写对照衡量实现变化。转接只计整条路径，单列解释器、临时文件和
额外复制。未满足该项等价判据的版本不参加计时。单轮、跨主机、跨批次的耗时只作历史线索。
建议复查两批均超过上游五倍的负载，先检查输出、工作量与启动成本，再检查热点和机器码。
这条筛选规则不决定 CI 成败，也不用于评价整个语言。

### PLB2 矩阵乘法定向对照

先按“生成独立程序目录”设置 CLI、WORK 和 p。需要完整的 upstream/plb2 工作副本、
upstream/bin/matmul 和 clang。独占采样期间请暂停其他构建及计时。

```sh
python3 -B bench/v1-repairs/matrix_costs.py "$CLI" "$p" "$WORK/upstream" "$WORK/matrix"
```

- upstream 为固定提交 1181b3b8 的原版 matmul.c，循环顺序 i/k/j，直接重编并与已有 bin/matmul
  核对中心值。tile-c 是另写的 C 对照，采用与 tile-ko 相同的连续布局、8×8 分块、按 k 顺序累加及标量余边。
  两份 C 沿用上游 Makefile 的 clang -O3 -fwrapv -flto。tile-ko 由指定 CLI 的默认 build 构建。
  该对照没有统一编译器的浮点收缩策略、运行时和数组检查。
- 对 CHECK_SIZES 的 39 种尺寸（含 1–18、248–256、512、768）的完整结果按行与上游 C 函数逐项比较，沿用
  math.isclose 的相对和绝对容差 1e-12。只在校验副本上把完整导出限制从 256 提高到 768。
  checks.json 保留源码、编译器和程序身份、输出摘要及最大绝对误差。
- 对 1、128、512、768 阶分别执行两批，每批预热一轮，正式采样 12 轮，轮换尺寸及三程序的全部六种顺序。
  每个进程都核对退出码、中心值标准输出和空标准错误。batch-a.json 和 batch-b.json 保留预热与正式样本，
  汇总仅计正式轮，分别对 wall_ms、cpu_ms、peak_rss_kib 报告中位数、MAD、极值及现有噪声标记。
- 每个输出元素从零开始，做 n 次乘法和 n 次加法。按 2n³ / (中位墙钟毫秒 × 10⁶) 计算有效 GFLOP/s。
  分母覆盖启动、分配、初始化、乘法、中心值格式化、输出与退出。1 阶仅供估计启动等固定成本的量级，
  不从其他尺寸中扣除。小尺寸易受启动影响，标噪声的结果仅作描述，不据此认定稳定倍数或单一瓶颈。

Release 指构建 kovenc 的 Cargo 配置。V1 生成目标文件时仍采用 LLVM 的
OptimizationLevel::None，不能将默认 build 解释为与上游 C 相同的 -O3。定位差距时先检查
各二进制的实际机器码，再对同一份 C 控制程序分别关闭浮点收缩及向量化，单列记录。

### cat、sort 与 wc

上游为 sbase 52f075d1 的 cat、sort 及 GNU coreutils 9.12 的 wc。GNU_WC 指向对应可执行文件。
旧版取 #997 合入时的复写。使用同一 CLI、LC_ALL=C 和相同参数，三方退出码、双流逐字节
一致后计时。两份 4 MiB 输入均为有效 UTF-8，排序为 8,192 行唯一键，wc 为 1 MiB，分别
统计行词字节和单个末尾换行。仅测这些输入，未测非法字节、等键次序或 UTF-8 分词。

```sh
D=bench/v1-repairs
UP="$WORK/upstream"
python3 -B "$D/stage.py" "$WORK/pre-reports" --before-reports
# 主表第三方固定在发现回退时的版本，默认导出已经包含后续 wc 优化。
mkdir "$WORK/b412"
git archive b412f1f6c2ecabe5ccab106440444e3ee8035035 bench/v1-repairs | tar -x -C "$WORK/b412"
python3 -B "$WORK/b412/$D/stage.py" "$WORK/pre-scan" --repository "$PWD"
for side in pre-reports pre-scan; do
    dir="$WORK/$side/bench/v1"
    bin="$WORK/$side/commands"
    mkdir "$bin"
    "$CLI" build "$dir/cat.ko" -o "$bin/cat"
    "$CLI" build --project "$dir/text/project.toml" --entry linesort.run -o "$bin/sort"
    "$CLI" build --project "$dir/text/project.toml" --entry wc.run -o "$bin/wc"
done
python3 -B "$D/record_costs.py" "$p" "$UP" "$WORK/pre-reports/commands" "$WORK/pre-scan/commands" \
    "$WORK/posix-costs" --posix "$GNU_WC"
```

要隔离 wc 扫描改动，比较 pre-scan 和默认导出。沿用上面的命令和目录，只运行两条 wc 负载。

```sh
"$CLI" build --project "$p/text/project.toml" --entry wc.run -o "$WORK/wc-scan"
PYTHONPATH="$D" python3 -B - "$WORK" "$GNU_WC" <<'PYTHON'
import os, sys
from pathlib import Path
import record_costs as rc
work, gnu = map(Path, sys.argv[1:])
root = work.resolve() / "scan-costs"
root.mkdir()
os.environ.update(LC_ALL="C", TZ="UTC", TMPDIR=str(root))
os.environ.pop("POSIXLY_CORRECT", None)
bins = {k: {"wc": v.resolve()} for k, v in [
    ("reference", gnu), ("previous", work/"pre-scan/commands/wc"), ("current", work/"wc-scan")]}
cases = [row for row in rc.posix_cases() if row[1] == "wc"]
launcher = rc.linux_launcher(root) if sys.platform == "linux" else None
hashes = rc.identities(bins)
commands, expected, checks = rc.prepare(root, bins, cases)
if len(cases) != 2 or any(c["valid"] != list(bins) for c in checks.values()):
    raise ValueError("wc outputs differ")
rc.save(root/"checks.json", dict(hashes=hashes, checks=checks))
for label in ("a", "b"):
    report = rc.batch(root, commands, expected, checks, launcher, posix=True)
    if rc.identities(bins) != hashes:
        raise ValueError("wc executable changed")
    rc.save(root/f"batch-{label}.json", report)
PYTHON
```

复写按 GNU 9.12 未设置 POSIXLY_CORRECT 的默认行为，在字节模式将 0xA0 视为
分词边界。未实现按宿主环境变量切换语义。性能输入中不含 0xA0。

### PNG、cronexpr 与 b3sum

旧版取本批之前的程序。上游固定 libpng cd08bc1a、Supercronic f3c366a4 与 BLAKE3 5598db50。
UP/bin 需要已构建的 cronexpr、b3sum。PNG_BUILD 是 libpng 单配置 Release 构建目录，
启用 PNG_TESTS、PNG_STATIC 和 PNG_SHARED，构建 pngtest 和 png_static。示例使用系统 zlib。
在上游 b3sum 目录运行 cargo test --locked --release --test cli_tests --no-run 后，
将 DEPS 设为对应的 target/release/deps。上游测试源码及依赖保持原样，原生断言和转接分开报告。

```sh
D=bench/v1-repairs
UP="$WORK/upstream"
python3 -B "$D/stage.py" "$WORK/pre-codec" --before-codec
for side in pre-codec replay; do
    dir="$WORK/$side/bench/v1"
    bin="$WORK/$side/codecs"
    mkdir "$bin"
    "$CLI" build "$dir/b3sum.ko" -o "$bin/b3sum"
    "$CLI" build --project "$dir/text/project.toml" --entry cron.run -o "$bin/cron"
    "$CLI" build --project "$dir/codec/project.toml" --entry png.run -o "$bin/png"
done
cc -O2 -I"$PNG_BUILD" -I"$UP/libpng" "$D/png_samples.c" "$PNG_BUILD/libpng18.a" -lz -lm -o "$WORK/samples"
bin="$WORK/replay/codecs"
python3 -B "$p/b3_output_checks.py" "$bin/b3sum" "$UP/bin/b3sum"
python3 -B "$p/b3_cli_tests.py" "$UP/BLAKE3/b3sum/tests/cli_tests.rs" "$DEPS" "$UP/bin/b3sum" "$bin/b3sum" "$WORK/rust.json"
python3 -B "$p/cron_time_checks.py" "$bin/cron" "$UP/bin/cronexpr"
python3 -B "$p/cron_go_checks.py" "$UP/supercronic" "$bin/cron" "$WORK/go.json"
for check in cron_layout_checks cron_field_checks; do
    python3 -B "$p/$check.py" "$UP/bin/cronexpr" "$bin/cron" "$WORK/$check.json" || exit 1
done
python3 -B "$p/png_filter_checks.py" "$bin/png" "$UP/libpng" "$PNG_BUILD/pngtest" "$WORK/samples" "$PNG_BUILD" "$WORK/png-check"
python3 -B "$D/conditional_exit.py" "$CLI" "$WORK/conditional.json"
python3 -B "$D/codec_costs.py" "$p" "$UP" "$WORK/pre-codec/codecs" "$bin" "$PNG_BUILD/pngtest" "$WORK/samples" "$WORK/codec-costs"
```

cron_go_checks.py 从指定提交读取 cronexpr 包的七个测试和一个示例。原版和进程桥
各跑同一清单，保留 Go 端时间转换及断言。另在 TZ=UTC、程序名 cronexpr 下核对 130 条表达式、
135 条布局及命令行。56 条既有时间检查直接按两侧可执行文件路径调用。空步进区间中有四条会使原版崩溃，
单独要求复写在限时内正常返回空日程。未覆盖守护进程、本地时区和任意程序名。
保留 --validate、--strict 及两参数速记入口。调度输出按整秒生成。
错误前缀直接绑定条件字符串会导致原生构建报 InvalidModel。conditional_exit.py
中的 usage_prefix 与 assigned_prefix 在两个入口分别复验直接写法和先初始化再条件赋值。

PNG 单参数只读，两个原版 CTest 通过独立目录转接，计时用显式输出。核对解码样本与元数据，
同一交错方式仍要求两版 Koven 输出文件相同。旧版将 Adam7 展平时核对像素、尺寸输出和其余元数据，
在 checks.json 记录排除原因，不将该旧版纳入计时。cronexpr 只计同一固定起点的 64 次调度，旧版不接受的
小数秒输入仅比较上游与新版。b3sum 对 64 KiB 输入比较二进制和十六进制输出，旧版二进制经
host_io.py 调用 --raw-to。conditional_exit.py 区分构建被拒和实际运行，不能把脚本成功解释为
所有用例已能构建。

## map-reduce 并发事件

以 [Rust by Example 的可编辑示例](https://github.com/rust-lang/rust-by-example/blob/dcc14f912bf8790792a2df082eddc82ab2539229/src/std_misc/threads/testcase_mapreduce.md)
为参照。UP 包含原文 mapreduce.md、原代码块 mapreduce.rs 和按原样编译的 bin/mapreduce。
p 为当前导出目录，CLI、UP 和新建的 OUT 都用绝对路径。

```sh
"$CLI" build "$p/mapreduce.ko" -o "$OUT/mapreduce"
python3 -B "$p/mapreduce_oracle.py" "$UP" "$OUT/mapreduce" "$OUT/events.json"
```

驱动校验原文摘要并重新编译原例，只为派生输入替换数据字面量。对照内置数据与标准输入、
长短行、空串、混合空白与 Unicode 分隔符。每组每种模式运行八次。沿用 check.py 的
reduction 检查每段输入、先后因果、单段结果及最终和，独立任务的完成顺序可以变化。
通过仅代表已观察的调度。输入仍限 1 MiB、256 段。

stdout.write 保证写尽，不保证跨线程原子写。默认模式让启动通知先入队，工作线程发送
结果，一个额外线程在计算时消费两种消息。主线程等待写线程结束后发总计。
--channel 先输出启动通知，在工作线程结束后读取结果，--after-join 逐一等待并按逆序输出。
借用字符串不能直接转移给线程，分段仍显式复制。默认模式为每段多发送一条启动消息，
保留队列占用及线程开销，不由正确性对照推算时间。Rust 和 Koven 的空白集合不同，
保留 Rust 使用的 U+0085，排除 U+001C 至 U+001F。

## 标准输入、词频和拓扑排序

沿用生成独立程序目录一节的 CLI、WORK、p，均用绝对路径。上游固定 sbase 52f075d1 的
tsort 和 benhoyt/countwords d8c5cf3a 的 simple.go。上游目录分别为 UP/sbase、UP/countwords，
前者以 clang -O2 构建，后者用 Go 1.27.3 编译至 UP/bin/countwords。需要完整的上游 Git 检出。
复用已导出的目录时不重复执行 mkdir 或 stage。

```sh
D=bench/v1-repairs
UP="$WORK/upstream"
mkdir "$WORK/prior"
git archive 2e46649414b88124dc40aff045eae80ffb07b5d7 bench/v1-repairs | tar -x -C "$WORK/prior"
python3 -B "$WORK/prior/$D/stage.py" "$WORK/before-streams" --repository "$PWD"
for side in before-streams replay; do
    dir="$WORK/$side/bench/v1"
    bin="$WORK/$side/streams-bin"
    mkdir "$bin"
    "$CLI" build "$dir/tsort.ko" -o "$bin/tsort"
    "$CLI" build --project "$dir/text/project.toml" --entry countwords.run -o "$bin/countwords"
done
bin="$WORK/replay/streams-bin"
python3 -B "$p/tsort_checks.py" "$UP/sbase/tsort" --sbase
python3 -B "$p/tsort_checks.py" "$bin/tsort"
python3 -B "$p/tsort_graph_checks.py" "$bin/tsort" "$UP/sbase/tsort"
python3 -B "$p/countwords_checks.py" "$bin/countwords" "$UP" --corpus
python3 -B "$D/record_costs.py" "$p" "$UP" "$WORK/before-streams/streams-bin" "$bin" \
    "$WORK/stream-costs" --streams
```

正确性回放使用管道。原版十倍语料额外调用上游 normalize.py 并核对 output.txt。追加样本
仅允许连续同频组内部换序，按字节处理，保留 Go 视为单词组成部分的 U+001C 至 U+001F。
另用 --limits 替换 --corpus 检查未关闭管道的超长词和大于 64 MiB 的输入，任一差异返回 1。
这两项仍有差异，不纳入通过数。

计时用同一文件重定向到标准输入。每次启动前重新打开文件，打开动作不计时，输入读取和输出
写入计时。基准中的词频各不相同，不做排序归一化。三方程序每轮均核对退出码和完整双流。
图包含稠密有向无环图、重复边和纯自环。保留预热记录，两批各 12 轮有效样本，噪声分开标记。

## 终端交互与解压复验

使用 Python 3.11 以上的私有 PTY。先按本文开头生成当前目录 p，使用 50f309953
的 stage.py 另导出 old，两个变量均指向导出后的 bench/v1。UP 中需要 Kilo 323d93b29、
zlib 51b7f2abd 的 bin/kilo、bin/minigzip 及 pigz fe4894f57 的 pigz/pigz。
计量目录必须是新路径，采样时不要并发其他负载。

```sh
mkdir -p "$WORK/old-bin" "$WORK/new-bin"
bin="$WORK/new-bin"
"$CLI" build --project "$p/terminal/project.toml" --entry events.run -o "$bin/events"
"$CLI" build --project "$p/codec/project.toml" --entry gzip.minigzip -o "$bin/minigzip"
"$CLI" build --project "$p/codec/project.toml" --entry gzip.run -o "$bin/pigz"
"$CLI" build --project "$old/codec/project.toml" --entry gzip.minigzip -o "$WORK/old-bin/minigzip"
python3 -B "$p/kilo_checks.py" "$UP/bin/kilo" "$bin/events" "$WORK/kilo.json"
python3 -B "$p/inflate_checks.py" "$bin/minigzip"
python3 -B "$p/gzip_checks.py" "$bin/minigzip" "$bin/pigz" --upstream "$UP"
python3 -B bench/v1-repairs/replay_costs.py "$p" "$UP" "$WORK/old-bin" "$bin" "$WORK/replay-costs"
```

Kilo 实际运行经 host_tty.py 转发窗口大小、原始按键与空闲脉冲。终端模式仍依赖宿主。
编辑器对照用同一可执行文件配预设的 raw 终端和输入协议，单列首次 HELP 与保存退出。
解压使用同一份压缩文件，所有输出先与 zlib 和 Python 逐字节比对。计量中的 input_MB_s
按压缩文件长度计算。两批均轮换三方顺序，保留墙钟、CPU、峰值 RSS 和噪声标记。

### Kilo 与 Bubble Tea 终端回放

仅验证交互时使用下列命令。沿用独立导出的 `p` 和 `CLI`，`UP` 下需有 antirez/kilo
323d93b29 的 bin/kilo 与 charmbracelet/bubbletea 5fa601554 的源码目录 bubbletea。
Go 版本满足该提交 examples/go.mod，Python 需支持 termios.tcsetwinsize。驱动使用私有 PTY。

```sh
(cd "$UP/bubbletea/examples" && go build -mod=readonly -o "$UP/bin/timer" ./timer)
"$CLI" build --project "$p/terminal/project.toml" --entry events.run -o "$WORK/events"
for name in kilo kilo_render kilo_navigation; do
    python3 -B "$p/${name}_checks.py" "$UP/bin/kilo" "$WORK/events" "$WORK/$name.json"
done
python3 -B "$p/timer_key_checks.py" "$UP" "$WORK/events" "$WORK/timer.json"
```

计时器先用导出目录中的 fixtures/timer/trace.go 驱动原版 Update 并对照每个事件的输出。
可用 `--trace` 传入先前从同一提交构建的轨迹程序，仍会检查 66 份轨迹的固定摘要。
交互组始终运行真实原版，比较暂停、恢复、重置、自然结束与退出，不比较随调度变化的剩余毫秒数。
宿主转接层负责 raw 模式、窗口事件、按键传输、计时脉冲和计时器的括号粘贴开关。
Koven 负责解释按键与粘贴边界。只要求复写端恢复原始终端属性，原版恢复状态单列。

Kilo 搜索组比较匹配帧首行、光标和实际存盘字节。原版按制表符展开后的字节偏移定位，
还将该偏移用于后续编辑。它可能跨过原始行末，插入时须补空格。测试覆盖视口变化、连续退格和
原文保护。未逐帧对照全部 ANSI 或任意非法编码。导航组另核对翻页后的虚拟行和未保存退出确认。

### Rust Book 搜索与线程池

BOOK 为 rust-lang/book 的 0dc9b6b273e51160f839868c1b8287a4e4221cec 工作副本。
CLI 和 p 沿用上方独立导出。需要 rustc、sha256sum 和本机回环，原版固定监听 127.0.0.1:7878。
每次运行使用新的输出目录。

```sh
mkdir "$WORK/book-results"
K="$CLI" P="$p" WORK="$WORK" EVIDENCE="$WORK/book-results" BOOK="$BOOK" bash bench/v1-repairs/rust_book.sh
```

- minigrep.book 按原书解释 argv。minigrep.testInsensitive 只测库函数，minigrep.run 保留旧回放的
  --ignore-case 转接。后两组不计入原 CLI 一致数。驱动允许已知差异，逐条检查退出码和双流。
- server.pool 在动态回环端口接收两个连接并与原书比较响应字节、完成顺序和退出事件。
  第六组仅对复写发送九个请求，以原版顺序响应为准，核对每个工作线程都至少执行两次。
- book_probes.py 在单文件和项目中核对直接与替代写法。lowering、internal 记录编译异常，
  expected、boundary、library 单列。直接写法修复后核对实际输出，禁止替代写法退化。

### Ledger 持仓损益、固定报价与标签

上面的 posting_reports.py 还运行 fixed_checks.py 和 price_precision_checks.py。
固定报价 159 条含 11 条原例和 3 条无效输入，其中一条原例与 211 条报表重复。高精度历史汇兑
比较 20 个双向输入，另验 10 条范围拒绝。拒绝只说明未静默截断，不计入与原程序相同的数量。
终值驱动中的 position_cases.py 覆盖 --plopen、固定与浮动批次、报价切换、--inject、分数和舍入。

```sh
python3 -B bench/v1-repairs/book_probes.py "$CLI" "$OUT/ledger-probes.json" --ledger
```

ledger-probes 独立核对两种入口。nested 逐次下标读取遇到 L0164，改用只借用一条 Entry 的辅助函数。
lines 在临时行序列的循环体内提前返回并传递 inout。在 a7bb50f6a 构建报 UnsupportedNode，
先绑定行序列即可运行。fcafd69b3 上原写法的两种入口均已输出 ok，无需该绑定。
原 Rust Book 探针仍使用无 --ledger 的命令。

### Ledger 重估、舍入与多目标汇兑

在固定的 Ledger 81c26c7b 上运行 posting_reports.py，使用上面的 WORK、CLI 和新导出的 p。
参考程序位于 WORK/upstream/bin/ledger。工作目录下会创建独立的 ledger-suite 目录。
不要合计各组条数，部分命令和派生输入有重叠。

```sh
python3 -B bench/v1-repairs/posting_reports.py "$WORK" "$CLI" "$p" "$WORK/revaluation"
```

- revaluation_checks.py 检查 363 条。覆盖先汇总再显示、恰好半分、首次报价、已清算子集、
  期末重估、连续报价后卖出，以及排序后调整行与收款人。
- round_checks.py 检查 103 条，其中 28 条与上一组输入及参数相同。
  显式 --round 的普通流水按报告日给分录估值，不再重复叠加逐日行情。
- exchange_checks.py 检查 118 条，包含与 211 条主表重合的上游命令。
  检查多目标切换、计价币种抵消、强制换汇和按金额筛选。保留 --unround 的独立路径。
- 同一可执行文件再跑 fx_checks.py 与 settlement_checks.py。结算失败案例中有 4 条只比较
  退出码、标准输出及不平衡诊断类别，源码摘录和批次注解存在差异。

book_probes.py --ledger 还验证 map_index。下标按值读取 MoveOnly 字符串违反 Guide 第 12 章，
两种入口均应报 L0136。先判断键存在再用 requireValue 借用可输出 USD 和 BBB。
同日报价直接保存已求得的 Amount 并借用，避免为币种名另建表或重复克隆。

### Ledger 中间报价、转账和零分量

posting_reports.py 还会运行 ledger_history_checks.py。复用上游 opt-historical.test 全部 24 个命令和期望输出，
另验 65 个跨报价日的场景、56 个带批次标注的转账、104 个多币种余额与零值。上游原例中有两条
已在 211 条主表中。变动发生在两个报价日之间时还要核对调整出现在哪笔流水和收款人是否重复。
多币种余额隐藏小于显示精度的分量，所有分量都隐藏时仍要输出零。

book_probes.py --ledger 加入 map_iteration。分组报表复制期初余额时，直接解构遍历 inout
MutableMap 的代码能通过检查，构建时出现 UnsupportedNode。只读遍历交给借用参数函数后输出 USD 和 12。
与此前列表迭代归在同一组候选限制下，尚未验证两者内部拒绝位置是否相同。

### Ledger 累计分组与排序

posting_reports.py 还运行 ledger_group_checks.py 的 393 条定向对照。累计余额与组内显示分开，
按交易聚合深度小计，保留首次出现的顺序，再对整组排序并截取窗口。普通流水继续走原有报价和
排序路径。核对重复账户、隐式父账户、关联与重写、分组标题及首报价。期初余额需复制，
每笔汇总需要额外的账户与币种索引。组名排序令日期倒退时，跨组持仓估值仍可能有差异。

### jq 命名文件与参数顺序

JQ_SRC 为 jq 1.7.1 的 71c2ab50 检出目录，JQ_REF 为同版上游二进制，p 为上方同一次导出。
所有路径使用绝对路径，OUT 使用新目录。

```sh
K="$CLI" P="$p" JQ_SRC="$JQ_SRC" JQ_REF="$JQ_REF" OUT="$WORK/jq-files" bash bench/v1-repairs/jq_files.sh
```

- 重复命名参数仍消耗两个操作数，已绑定的名称跳过文件打开和 JSON 解析。
  --rawfile、--slurpfile 与过滤器文件按字面路径打开短横线，位置参数的短横线仍从标准输入读。
  所有命名文件读取完才加载过滤器，-f 也可以放在文件名后。
- 文件和字节 75 项、连续 JSON 值 24 项、文件错误 15 项、转义顺序 169 项、过滤器顺序 37 项。
  原版和候选同用 jq 作程序名时检查退出码和完整双流。连续值另保留实际可执行文件路径的
  对照，原版按 argv[0] 输出错误前缀，复写固定使用 jq，绝对路径模式下的差异单列。
- 文件错误位置 71 项、容器与字面量 158 项、指数及分隔符 212 项。各组有交集。
  字节列在报错时回扫，目录错误由 Directory.list(path,0) 辅助判定。十进制显示存储有效数字与
  小数位数，极小值按上游下限舍入。jq_numeric_upstream.py 从 jq.test 中复用 19 条原测，
  同时核对上游预期、退出和双流。jq_decimal_compare.py 另验 54 条比较、排序和极值。
- 两侧都是字面量时，以符号、十进制数量级和去掉尾零的有效数字比较。临时空间随文本长度增长，
  不按指数补零。任一侧是计算结果时仍使用 Double。混合比较可能不具传递性，极值按输入顺序
  逐项选取，最小值相同取首项，最大值相同取末项。
- 上游调用宿主 qsort。jq_files.sh 在构建时按宿主选入口，保存在 receipts/entry.txt。
  jq.run 按 Linux 参考程序的顺序归并，额外需要线性索引缓冲。jq.runDarwin 使用取样分区、
  短序列插入和深度限制，超过预算用标准库堆排序。保留原始索引作为相等键的次序。
  不依赖交换比较参数来反转顺序，NaN 比较不满足该规则。共享容器的排序仍须检查内部元素。
  jq_order_checks.py 单列 6,267 个输入，按同宿主原版逐字节判断。两端的输出摘要允许不同，
  不能推及其他 libc 或所有非传递比较。
- jq_entry_checks.py 复用 17 条上游记录及 67 个派生对照，共 82 个不同输入。
  from_entries 按 key、Key、name、Name 取第一个有效键，显式 value 为 false 或 null
  时仍保留。过长的错误摘要按字节截断，切入 UTF-8 字符时使用替代字符。
  另跑原版 shtest 的 29 组直接选段及输入、原始输出与正则回归。
- conditional_exit.py 用 error_detail 和 early_error 检查错误退出路径。先用 when 选择字符串，
  随后按条件提前退出，可能通过前端后在原生构建报 InvalidModel。复写先判断是否直接退出，
  需要详细诊断时才构造消息。两个入口都核对简短和详细输出，没有增加复制或 I/O。
- 保留文件大小上限 64 MiB。--slurpfile 复用 wire 的可逆字节标记，在 JSON 字符串解转义后
  再恢复并校验字节，避免把合法私用区字符误当标记。含标记的字符串需要额外的字节缓冲。

## clox 会话与文件对照

先用上面的 stage.py 生成 p。把 SRC 指向干净的 munificent/craftinginterpreters
71981404a0e283ef6a9981fbc9c71c1e57c8f23b，所有路径取绝对路径。输出目录须为新目录。

```sh
K="$CLI" P="$p" SRC="$SRC" OUT="$WORK/clox-run" bash bench/v1-repairs/clox/run.sh
```

脚本重新编译原版 C 程序、Koven 的 lox.run 和 readLine 探针，使用同一份输入核对
退出码、标准输出和标准错误。原版脚本还要满足上游预期注释。伪终端保持打开，
收到提示符后才发下一条命令。只回放相关脚本，不运行 Dart、基准或整个语料。
receipts/clox.json 分列原版和候选结果，match 为 false 的条目仍有差异。
现有偏差只允许精确记录的输出，进程崩溃不计作已知差异。

- 脚本选段含 125 个原文件，其中 function、call、return 共 26 个，与原选段重叠 3 个。
  文件与交互相关的 285 条检查里，6 条已知差异仍须分别核对。伪终端单独验证提示和错误恢复。
- lox.replay 只接受一个录制文件路径。一次读入最多 64 MiB，按 C 原例 fgets 每段至多 1,023 字节，
  遇 LF 停止，保留 CR、文件末段和原始字节。沿用同一个解释器会话，段内扫描止于首个 NUL。
  额外保留整份输入，每个高位字节可能扩展为四个 UTF-8 字节，输出前先等待文件读完。
  receipts/recording.json 将 103 组中的标准输入和录制文件结果分列，不将离线通过计为交互通过。
- 异常展开时，仍开放的捕获按逻辑位置映射到当前活跃的绑定或操作数。正常离开作用域的
  闭包继续使用原绑定。内部调用位置不使用合法的用户标识符。receipts/captures.json
  单列 32 组双入口对照。异常后有开放捕获时，优先使用活跃绑定和操作数。
  未占用的位置只记录最近一次写入的数字、布尔或 nil。对象写入会清除旧快照。
  receipts/inactive.json 另验 22 个原版对照和 5 个只运行 Koven 的对象覆盖负控，
  不调用原版去读取可能失效的对象。每个曾使用的位置可能增加一个标量槽，未做性能计时。
- 文件模式限 64 MiB，按首个 NUL 截断。非法 UTF-8 文件复用 wire 字节标记，
  每个高位字节可占四个 UTF-8 字节，输出还原原始字节。交互模式仍用 stdin.readLine。
  它丢失 LF、CRLF 和无换行 EOF 的区别，还会拒绝非法 UTF-8。
  按物理行分出 1023 字节段时，长行的首段也可能等到换行才执行。
- 表达式、复合语句用显式工作栈，函数调用仍有 63 层限制。保留会话中的语法树、
  字符串及被闭包引用的环境。交互入口额外保存活跃绑定名、异常捕获索引和待计算的操作数。
  索引随异常保留的环境增长，跨调用需要保存和写回待计算的值。
  未验证任意解析深度、长会话内存上界或任意损坏输入。
- book_probes.py --map-remove 核对 MutableMap 字段的直接删除与传给 inout 函数的替代实现。
  两种入口分别保存检查和构建结果。当前脚本也允许编译器补齐后直接输出 0。
- book_probes.py --clox 单独核对分支借用与问号传播、inout 对象的列表字段迭代。
  单文件和项目分别核对检查、构建、退出状态和替代写法的输出。

## xsv 连接、展开和频数

基于上面的 p，使用绝对路径。XSV 是独立的干净 BurntSushi/xsv 检出目录，
固定 2b4cbaa0eecf7b507a612632fe00289b1b358c15。输出使用新的临时目录。

```sh
(cd "$XSV" && CARGO_TARGET_DIR="$WORK/xsv-target" cargo test --locked --no-run --test tests \
  --message-format=json > "$WORK/xsv-build.jsonl")
K="$CLI" P="$p" UP="$XSV" CARGO_LOG="$WORK/xsv-build.jsonl" OUT="$WORK/xsv-run" \
  bash bench/v1-repairs/xsv/run.sh
```

驱动从同一次 Cargo 构建定位 xsv 和集成测试程序，核对源码、锁文件与测试输入。
rust_text.py 的 xsv-join 组只选 join、select、flatten、frequency、table 和 headers。
另跑 partition 和 split，分别记录原版、Koven 直接执行、既有 host_io.py 创建目录后执行。
若直接执行仍缺建目录能力，须同时匹配两个失败名、缺失路径、文件摘要与错误原因。
receipts/partition.json 保留实际结果。门禁通过仍可能有明确登记的原生失败。

- join 比较退出码、两条输出流、输入文件不变以及新旧目标的名称与内容。
  测试仅使用私有临时文件，避免输出指向真实数据。上游会在部分错误返回前截断目标。
  非等宽记录在索引构建、流式读取和交叉连接时的出错顺序不同。
  仅在发生非连续索引读取并遇到 BOM 时重新解析，允许字段跨越多行。
- flatten 无输出路径选项，拒绝 -o 和 --output。读取错误时只返回已刷出的制表块。
  frequency 按计数排序，原版对并列项不保证顺序，单独检查合法排名和重复次数。
  候选并列时按首次出现排序，限额截断并列组时可能选中不同的值。
  频数命令在选列语法检查后打开输出，列名错误、短索引和非等宽数据可能留下空文件。
  仅在私有目录使用 -o，不要与输入或索引重名。验证过期索引时独立构建
  csvtool.timedFrequency，宿主传入纳秒时间，程序按上游整秒精度比较。
  直接执行无法获得文件时间，和注入时间的结果分列在 receipts/index.json。
- 原始字节复用 wire。输入各限 64 MiB，仍保留表和输出，含 BOM 的连接可能保留额外字符数组。
  未实现原版频数索引并行加速。输出与输入别名、缺失路径的错误文案、所有命令的全部
  非法参数未验证等价。xsv/probes 记录通过前端但构建报 InvalidModel 的写法与独立函数替代。

## 文件错误与目录标准输入

使用新导出目录，令 `p` 指向其 `bench/v1`，`up` 包含 sbase 的 cat、tsort 和 countwords 的
simple.go 及其编译产物 `bin/countwords`。固定 sbase 为 `52f075d1`，countwords 为 `d8c5cf3a`。
对照包括退出状态、标准输出、标准错误和写文件模式的实际字节。

```sh
out=$(mktemp -d)
"$CLI" build "$p/cat.ko" -o "$out/cat"
"$CLI" build "$p/tsort.ko" -o "$out/tsort"
"$CLI" build --project "$p/text/project.toml" --entry countwords.run -o "$out/countwords"
python3 -B "$p/cat_checks.py" "$out/cat" "$up/sbase/cat"
python3 -B "$p/cat_paths.py" "$up/sbase/cat" "$out/cat" "$out/cat-paths.json"
python3 -B "$p/tsort_checks.py" "$out/tsort"
python3 -B "$p/tsort_graph_checks.py" "$out/tsort" "$up/sbase/tsort"
python3 -B "$p/tsort_paths.py" "$up/sbase/tsort" "$out/tsort" "$out/tsort-paths.json"
python3 -B "$p/countwords_checks.py" "$out/countwords" "$up"
```

两份路径报告中 `host` 单列，允许保留已知诊断或与上游一致，仍检查状态、双流和意外文件。
严格项按 [核查表](coverage.md) 统计。所有权检查的直接例与对照另见[编译器问题](compiler-gaps.md)。

## 切片、统计和拓扑排序合并流

按前文生成新目录。设置 `p`、`up`、`CLI`。将 `XSV` 和 `TESTS` 分别指向 xsv `2b4cbaa0`
同一次锁定 Cargo 构建的命令和测试程序。用独立输出目录反向应用单个补丁得到旧版 tsort，
全程不改冻结语料。Linux 宿主需提供伪终端。

```sh
d="$PWD/bench/v1-repairs"
out=$(mktemp -d)
"$CLI" build --project "$p/text/project.toml" --entry csvtool.run -o "$out/xsv"
python3 -B "$d/rust_text.py" xsv-slice "$TESTS" "$XSV" "$out/xsv" "$out/upstream.json"
python3 -B "$p/slice_cases.py" "$out/xsv" "$XSV" "$out/slice.json"
python3 -B "$p/index_cases.py" "$out/xsv" "$XSV"
python3 -B "$p/xsv_stats.py" "$out/xsv" "$XSV"
python3 -B "$p/xsv_byte_checks.py" "$out/xsv" "$XSV"
cp "$p/tsort.ko" "$out/"
(cd "$out" && git apply --no-index -R "$d/programs/tsort-streams.patch")
"$CLI" build "$out/tsort.ko" -o "$out/previous"
"$CLI" build "$p/tsort.ko" -o "$out/tsort"
python3 -B "$p/tsort_stream_checks.py" --build-buffered "$CLI" "$out/buffered"
python3 -B "$p/tsort_stream_checks.py" "$out/tsort" "$up/sbase/tsort" --buffered "$out/buffered" --baseline "$out/previous"
```

仅在明确使用 release 版 xsv 时才给统计驱动加 `--release`，额外 4 项触发有符号整数溢出。
拓扑排序原生与宿主转接分别记录。转接入口以临时源码更换 main 的委托，Python 将实际
`isatty` 和 `st_blksize` 推得的缓冲大小交给复写程序。它不提供通用 stdio 或终端能力。
普通输出流和写文件模式仍需通过原有对照。

## PNG 交错写回和 pigz 列表

沿用上文 PNG 章节的 CLI、p、UP、PNG_BUILD、WORK、bin 和 samples，另需固定的
madler/pigz fe4894f5，目录中已有 pigz 和 unpigz。报告写到新路径。

```sh
for entry in gzip.run:pigz gzip.minigzip:minigzip gzip.unpigz:unpigz; do
    "$CLI" build --project "$p/codec/project.toml" --entry "${entry%:*}" -o "$bin/${entry#*:}"
done
python3 -B "$p/png_suite.py" "$bin/png" "$UP/libpng" "$PNG_BUILD/pngtest" "$WORK/samples" "$WORK/suite.json"
python3 -B "$p/gzip_list_checks.py" "$bin/pigz" "$UP/pigz/pigz"
python3 -B "$p/gzip_list_corrupt.py" "$bin/pigz" "$UP/pigz/pigz" --png "$bin/png"
python3 -B "$p/gzip_list_boundaries.py" "$bin/pigz" "$UP/pigz/pigz"
python3 -B "$p/gzip_checks.py" "$bin/minigzip" "$bin/pigz" --upstream "$UP"
python3 -B "$p/inflate_checks.py" "$bin/minigzip"
python3 -B "$p/pigz_replay.py" "$UP/pigz" "$bin/pigz" "$bin/unpigz" "$WORK/pigz.json"
python3 -B "$D/book_probes.py" "$CLI" "$WORK/loop.json" --loop
```

最后一项复验[编译器问题 22](compiler-gaps.md#第-22-组的最小复现)。原版 make test 与逐段核对分开记录。
缺少 compress 的宿主单列跳过的 LZW 管线。列表仅对照 gzip，64 MiB 解压上限按同一文件内所有成员累计。

## Ledger 批次与结算精度

沿用前文导出的 p、CLI、D 和 WORK，up 下放 Ledger 81c26c7b 的源码 ledger 和原版 bin/ledger。
使用空输出目录，保留各驱动独立回执。批次清单含已知差异，范围见[核查表](coverage.md#ledger-批次与隐式对手分录)。

```sh
app="$WORK/lot-ledger"
"$CLI" build --project "$p/text/project.toml" --entry ledger.run -o "$app"
python3 -B "$p/ledger_lot_checks.py" "$app" "$up/bin/ledger" "$up/ledger" "$WORK/lots.json"
python3 -B "$p/ledger_lot_precision.py" "$app" "$up/bin/ledger" "$WORK/precision.json"
python3 -B "$p/ledger_lot_eval.py" "$up/bin/ledger" "$app" "$WORK/lot-eval.json"
python3 -B "$p/ledger_multi_checks.py" "$app" "$up/bin/ledger" "$up/ledger" "$WORK/multi.json"
python3 -B "$p/ledger_lot_inventory.py" "$app" "$up/bin/ledger" "$up/ledger" "$WORK/inventory.json"
python3 -B "$D/book_probes.py" "$CLI" "$WORK/temporary.json" --temporary
```

最后一条复测临时序列循环内拼接字段的构建边界。命令成功并不表示所有直接写法均能构建。

## Ledger 交易配对

复用上一节的目录和程序。前三条分别对照原版批次选择、卖出金额及打印和交易草稿。
最后一条独立核对 [P1 第 24 组](compiler-gaps.md#第-24-组的最小复现)。

```sh
python3 -B "$p/ledger_matching.py" "$app" "$up/bin/ledger" "$up/ledger" "$WORK/matching.json"
python3 -B "$p/ledger_match_amounts.py" "$app" "$up/bin/ledger" "$WORK/disposals.json"
python3 -B "$p/ledger_match_sessions.py" "$app" "$up/bin/ledger" "$WORK/drafts.json"
python3 -B "$D/book_probes.py" "$CLI" "$WORK/sibling.json" --sibling
```

原测中的脚本使用 xact。上游未启用 Python 时，依赖 Python 绑定的断言单列跳过。
批次显示清单与原测有交集，按编号核对，不能相加。
