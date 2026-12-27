# V1 复写修复的回放

[修复合同](../../docs/specs/active/1424-v1-survey-repairs.md)列出原例、负控、已知差异及成本。
以下命令在仓库根目录执行。先设置 CLI 为候选 kovenc，FROZEN 为冻结版二进制，WORK 为独立目录。
目录中需要已有的上游工作副本与可执行文件，完整回执放在仓库外或 .local-artifacts。
不要把候选文件写入原验证分支。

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

默认 stage 先校验 SPEC-1424 原始修复版，再应用 WAL 和 Ledger 差异并校验第二组源码。
--base-only 保留前一组。OLD_CLI 可以是 v0.102 的编译器。只比较应用改动时，两者均用 CLI。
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

## Ledger 补充对照

上面的 ledger_cases.py 输出目录第一行给出本次产物位置。确认 comparison.json 完整后，将该绝对路径设为 SUITE。
以下两组核对退出码、标准输出及标准错误，不加入上游 9,936 项的计数。

```sh
(cd "$WORK" && python3 -B "$p/rewrite_checks.py" "$SUITE/ledger" "$SUITE/rewrite.json")
(cd "$WORK" && python3 -B "$p/valuation_checks.py" "$SUITE/ledger" "$SUITE/valuation.json")
```
