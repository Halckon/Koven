"""Build a fresh program checkout. Preserve SPEC-1416 as a separate input."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tarfile

SURVEY = "1acda016f2784af1ed9c27faf22a32bf3b045143"
HERE = Path(__file__).resolve().parent


def export_survey(destination, repository):
    destination.mkdir()
    with subprocess.Popen(["git", "archive", SURVEY, "bench/v1", "scripts"],
                          cwd=repository, stdout=subprocess.PIPE) as process:
        with tarfile.open(fileobj=process.stdout, mode="r|") as archive:
            archive.extractall(destination, filter="data")
        if process.wait():
            raise ValueError(f"missing survey commit {SURVEY}")
    return destination / "bench/v1"


def source_digest(target):
    """Detect even a successful git apply that skipped paths under a parent worktree."""
    digest = hashlib.sha256()
    for file in sorted(target.rglob("*.ko")):
        digest.update(file.relative_to(target).as_posix().encode() + b"\0")
        digest.update(hashlib.sha256(file.read_bytes()).digest())
    return digest.hexdigest()


def stage(destination, repository, base_only=False, before_fx=False, before_reports=False, before_codec=False):
    target = export_survey(destination, repository)
    programs = HERE / "programs"
    # The patches are relative to the pinned export, never to the caller's Git index.
    def apply(names, expected):
        subprocess.run(["git", "apply", "--no-index", "--whitespace=error",
                        *(programs / f"{name}.patch" for name in names)], cwd=target, check=True,
                       env={**os.environ, "GIT_CEILING_DIRECTORIES": str(target.resolve().parent)})
        if source_digest(target) != expected:
            raise ValueError(f"staged Koven programs differ after {names}")

    apply(("matmul", "network", "text"),
          "61c3343be34daa605cc4f925b5c9eccab267612c219ac8de91bdd73818646444")
    if not base_only:
        apply(("wal", "ledger"),
              "053713ee3cc3b2488120be8732b88d1be7b229e8a1e2fb67cd676a81396cf5dd")
        if not before_fx:
            apply(("ledger-fx",),
                  "cb723e1c0c24c43c40aa601b11656f84a7f403d1b5a7b1876d2a34fde7195bc0")
            if not before_reports:
                apply(("ledger-reports",),
                      "e7667a4779d7cf7ba1363ba25710ed9890bb87d088ac6d0038a74f23f7aa90e7")
                apply(("wc",),
                      "1876e68e352bd6c315a2e4e9c2ba68b95e14bf425e47bb47ef6c8c2cae4f29b0")
                apply(("byte-streams",),
                      "30707c1eb49dc9de17f4e8d01ef124a199739f1459260e006063340943fcf9c1")
                apply(("ledger-groups",),
                      "db210393ab783f4cd4ba6707c6465ce80d70419ebd85dc1c03290c8aef261d00")
                apply(("ledger-register",),
                      "458727adc5ef8a0bffc274e1d67f5fc7e5f380f34642e07ec501bb6f9f9028ac")
                apply(("goawk-utf8",),
                      "b3167b2eec275c9184b561dd9aad649669d34064fa5d1f34715fcccbeae1ec70")
                apply(("ledger-next",),
                      "2ee573ec16698db459e7f0541ea401a3df2c7a888bdd4d209c9c9b3c74916d2b")
                apply(("http-ranges",),
                      "01bde4b4ddc7db909dd9efd133380d3bb0ff37b71b12ef2edd9b64315c420a7a")
                apply(("regex-bytes",),
                      "3885a747f3b3f1c3898ee8e8b242bcfc81287bb2ea0adf465324bedc3ed0873d")
                apply(("bolt-bytes",),
                      "f18a11fe3b7a327b0b9cb43c63ae9f0b93980586035b898b532e0cd9bf4b9330")
                apply(("fft-pipes",),
                      "cce71a687d8720c956756ec632c66f53107c0321dda33eb7aafcf735fa6a869b")
                apply(("fft-long",),
                      "92be800dc15d97a11526aadad6ed955ab3b8b532a03c1a70f292b5d0f367bffc")
                apply(("http-schedule",),
                      "92e86b4c33d332f6c8eba964fb2ad1d4fe4a981bea7e7656abaffa3849144b37")
                apply(("csv-bytes",),
                      "ed70a1ac0294446d1897d6c42213b691d1fa56411bb8075645ed4001b6aaf62e")
                apply(("rg-bytes",),
                      "abb6ade061dde0a331cdd819b84309da3a05edb6336abe14a00426c5b1010dab")
                apply(("ledger-posting-date",),
                      "2ab76e32d999f167c79937ee73030c7e46286afe4b5d4d84a292548a1db43d70")
                apply(("rg-mode", "level-bytes", "jq-raw"),
                      "7d1235ac610b2e234a562cd77b7b231fad136c9c56e15d0f89da0918630e8835")
                apply(("ledger-records", "xsv-order-search"),
                      "48a61fa23959aa577ef2a3ac125c415724d631be1b0ecc4a4dba6f4e48fba924")
                apply(("cat-direct", "ledger-zero", "jq-input"),
                      "23f3fcfdeaa32e40c1423f62de1ed9ae6b3ee64725aff527f1f7ffdbacca9583")
                if not before_codec:
                    apply(("png-filter", "cron-time", "b3-output"),
                          "4bc812ff9a137a18170a2ab2829b74d447f8a27acb4c2553284a04efcd9213bf")
                    apply(("wc-scan",),
                          "2335835ceb7fc6f142e6379accd935fb0a6f9821f70cd4d1934782120b56b486")
                    apply(("stream-inputs",),
                          "6434952c2160d513e481d8cd834e75678a92ae21f0ba9500e0795e45a4934a2e")
                    apply(("ledger-terminal",),
                          "5faa6cda3ea485d98fbec2fd1c2d7c32278428cc3da7c8ecd7d143160a46a226")
                    apply(("ledger-period", "goawk-priority"),
                          "1b5d97b944fe75755ba9ad704364de6e5bb8cea7f39509940a7c17d50d59044e")
                    apply(("kilo-search",),
                          "dae4a51d183f03021e94feccb8306f671da333379c30be09ae285806f329a29b")
                    apply(("matrix-read",),
                          "8662cd7e8b2a8abf1374d215fdb1377256e56f7ad722dcfb331ea29dad98a9e7")
                    apply(("deflate-tables",),
                          "316db6a1ab9b30f628223843d77f6445f2df91ca6b5dec20d062b417275cf9b3")
                    apply(("ledger-recovery",),
                          "67c420b7a056f895c69913c6332a33c8416507e866c6c7484d4b5acc6e0cf705")
                    apply(("ledger-conversion", "goawk-properties", "matrix-eight"),
                          "97e3feeb87dce669d15d1efc0f6e97c52168af9546c90cf572e7f5e308424ac9")
                    apply(("book-search", "book-pool"),
                          "a1c7c07b0f5634cdd10241dff34c5b70b23ac88a91e07d124dcaeb5cacb1db65")
                    apply(("ledger-positions",),
                          "cd6cf3f6aa4ca67640bb29d8a7b1872be07033f28afc0d178dbde581d0f78e06")
                    apply(("level-wal",),
                          "a69f122550be16dbc7fa6ed33904c1af21a5042a7cebe68f02f7b225876d3e50")
                    apply(("lox-repl",),
                          "492f31644f57633cb7d9045de7d6c4ab5e50fa02332d124e90ba844b1ae2166b")
                    apply(("xsv-join",),
                          "8144f0740ab75a8b1e7827ecdd8c783649a5a0d3de0f74ba4807786a0f8c4fd7")
                    apply(("xsv-records",),
                          "e3f0b74f13e57acd9c3c44381dbfdfeadcfb8e02a3e974d4f09650b214039890")
                    apply(("ledger-revaluation",),
                          "ab624d2461ddc839147135840c32b9616937db14bbc9f7af57561db42fdabbbe")
                    apply(("ledger-pricing",),
                          "dbf1f580e6987c020b09ec29b70e15c4131e3acfb88a150a7f742f43f483c563")
                    apply(("ledger-history",),
                          "181ca92deccd4a8d1a8b286a8d4386f2217af96b33aa792a880fe653bbf51e27")
                    apply(("jq-files",),
                          "93f21800adbcf52c4035a4b33f8f433e268e3b586776dc37fa5e3a63e23ad54b")
                    apply(("jq-diagnostics",),
                          "0075aee8617056eb918984323a56b5cd9dcdf9d41e63f4ebdc8842d43cc0767e")
                    apply(("goawk-input",),
                          "7eb017a333741213d46958bd49489ee9735597c61f6d4bb4a7deed8e2d265056")
                    apply(("ledger-cumulative",),
                          "ed7765e9380bed6441228c9ff547aebff85ddf946960a773cb1f18f1b1cb61f5")
                    apply(("ledger-settlements",),
                          "656933631f909b8e6c64521273e119286269a45ec6d90b6cf6ea3f041727f183")
                    apply(("decimal-redirection",),
                          "57ef18fc0a6b7cdc9b6a07505a2b32f22eb05955044a80e86dc2653dbb02c37d")
                    apply(("cron-bolt",),
                          "4664acd5c8c018a8d95460209dadd264efd504780f9f940efeee3428eb0d26e6")
                    apply(("mapreduce-output",),
                          "80f0f42fa7b6e79c45730e5a11f3dbae6cf3415da9d8df53ff976b6df24a927e")
                    apply(("ledger-eval",),
                          "b5217f8204d34d481d7861dfb5851221c3a21fb276942891c10cdfbda76572a2")
                    apply(("clox-recording",),
                          "31675935621d2e26fa164fb630f7a826874db1e4752138e522b959e5117f2ff2")
                    apply(("ledger-calls",),
                          "9a58ae7b865cee7e59cd38809e2d18909cd96637906dedf4c3a0103c0dff7c04")
                    apply(("ledger-context",),
                          "3f16ff1bdfc070287c7bf96bad042e3bb4c7e4161b69b055f52c16f873ceb266")
                    apply(("clox-captures",),
                          "8359942dada2b8a14dcabc13c29b3ef38fff562af9de2c4a79db8cf0c1d8f30d")
                    apply(("jq-collections", "awk-occupied"),
                          "aae107d221f9bd017106390c1d82c1d96cceee83fbb14cf073557bf2ef669af5")
                    apply(("wc-command", "sort-numeric", "http-mime"),
                          "a6993ecd200f3319b9f426309cc38e278638349a92eb0f61f9c0317f42fbdb3b")
                    apply(("terminal-input",),
                          "ceb134b88be209e6083c57ffe86e3c7f44acd1233a8f9fb2aa44d6897c1c0583")
                    apply(("ledger-session",),
                          "a548e54de75a8b79bcde5d4a9713fa95622018fa20d625586bf46f661f5a265a")
                    apply(("minigrep-paths",),
                          "462bdd577745c5f6ac90eae9d8d83cb92721d900d473e29846368ca1759355a1")
                    apply(("clox-inactive",),
                          "c2600ef1292ab668e28b588189b567332d9ad60ade703cdbac3c521726ad8174")
                    apply(("command-errors",),
                          "07119ec16b34fce0d83fc3e163a5f747dc91f988157f98888cef98592a44e393")
                    apply(("tsort-streams",),
                          "3b5e67c5e1a7191399d8493fbb87734ad52380a80b648669abd88b2120d96638")
                    apply(("xsv-slice",),
                          "a9c6766e821b05e568a088155a1df9dff1bb5243f842956bdacbf2e81831a3cb")
                    apply(("level-snapshot",),
                          "e2d5799e9e4dd6f6ac3ec5ec747e1738f65a5012ae986062399d747972c1e1d2")
                    apply(("png-adam7", "pigz-list"),
                          "916602581dc3e8333b524b833ab6f19e0ec1542cc0dc0da76de0c34ed9ba0fc5")
                    apply(("ledger-lots",),
                          "37facb7660ceb9ee9916948df0919be88537f756ae1c584ed77a0f4fd08b847f")
                    apply(("ledger-matching",),
                          "fbf827bb58d2cd4d0c564ee79286779d273d2ad198c049483e9fe6ff65afbb77")
    # The frozen scripts include terminal_cases.py for PTY and timer tests.
    # Keep every original driver available alongside the repair probes.
    for path in sorted(programs.glob("*.py")):
        output = target / path.name
        if output.exists():
            raise ValueError(f"repair driver would overwrite frozen file: {path.name}")
        shutil.copyfile(path, output)
    # Supply the trace driver expected by the frozen terminal_cases.trace_oracle.
    timer = target / "fixtures/timer"
    timer.mkdir()
    shutil.copyfile(programs / "trace.go", timer / "trace.go")
    return target


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--repository", type=Path, default=HERE.parents[1],
                        help="Git checkout containing the pinned validation commit")
    variants = parser.add_mutually_exclusive_group()
    variants.add_argument("--base-only", action="store_true",
                        help="export the pre-positioned-write SPEC-1424 programs")
    variants.add_argument("--before-fx", action="store_true",
                          help="export the a8939eb31 Ledger and positioned WAL sources")
    variants.add_argument("--before-reports", action="store_true",
                          help="export the Ledger report sources merged in PR #997")
    variants.add_argument("--before-codec", action="store_true",
                          help="export the program sources before the PNG, cronexpr and b3sum changes")
    args = parser.parse_args()
    print(stage(args.destination.resolve(), args.repository, args.base_only, args.before_fx,
                args.before_reports, args.before_codec))
