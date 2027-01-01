//! Koven 标准库源码包的 Cargo 边界。

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn koven_source_package_is_present() {
        let prelude = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("koven")
            .join("prelude.ko");

        assert!(prelude.is_file(), "lang-std 必须保留 Koven 源码真源");
        let ranges = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/algorithms/ranges.ko");
        assert!(ranges.is_file(), "通用 take 必须由标准库 Koven 源码实现");
        let transforms =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/algorithms/transforms.ko");
        assert!(
            transforms.is_file(),
            "只读集合算法必须由标准库 Koven 源码实现"
        );
        let text = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/text/text.ko");
        assert!(text.is_file(), "文本公共算法必须由标准库 Koven 源码实现");
        let io_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/io/path.ko");
        assert!(io_path.is_file(), "Path.join 必须由标准库 Koven 源码实现");
        let stdout = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/io/stdout.ko");
        assert!(stdout.is_file(), "标准 stdout 必须由 Koven 源码声明");
        let stderr = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/io/stderr.ko");
        assert!(stderr.is_file(), "标准 stderr 必须由 Koven 源码声明");
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/io/file.ko");
        assert!(file.is_file(), "koven.io.File 必须由 Koven 源码声明");
        let math = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/math/math.ko");
        assert!(math.is_file(), "koven.math 必须由 Koven 源码声明");
        let big = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/math/big.ko");
        assert!(
            big.is_file(),
            "koven.math 的任意精度数值必须由 Koven 源码实现"
        );
        let concurrent =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/concurrent/concurrent.ko");
        assert!(
            concurrent.is_file(),
            "koven.concurrent 必须由 Koven 源码声明"
        );
        let net = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/net/net.ko");
        assert!(net.is_file(), "koven.net 必须由 Koven 源码声明");
        let system = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/system/system.ko");
        assert!(system.is_file(), "koven.system 必须由 Koven 源码声明");
        let environment = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/system/environment.ko");
        assert!(
            environment.is_file(),
            "koven.system 的只读环境变量必须由 Koven 源码实现"
        );
        let assertions = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/test/assert.ko");
        assert!(
            assertions.is_file(),
            "测试模式的断言必须由标准库 Koven 源码实现"
        );
        let pair = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/core/pair.ko");
        assert!(pair.is_file(), "内建环境 Pair 必须由标准库 Koven 源码声明");
        let members = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/builtin/members.ko");
        assert!(
            members.is_file(),
            "内建环境的只读成员必须由标准库 Koven 源码声明"
        );
        let result = Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/core/result.ko");
        assert!(
            result.is_file(),
            "内建环境 Result 必须由标准库 Koven 源码声明"
        );
        let collections =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("koven/collections/collections.ko");
        assert!(
            collections.is_file(),
            "koven.collections 必须由标准库 Koven 源码实现"
        );
    }
}
