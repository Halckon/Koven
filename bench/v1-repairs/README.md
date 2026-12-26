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
