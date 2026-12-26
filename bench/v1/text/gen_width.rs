// Use the libunicode_width-*.rlib built by the pinned xsv release.
// rustc --edition=2021 --extern unicode_width="$rlib" gen_width.rs -o "$generator"
use unicode_width::UnicodeWidthChar;

fn main() {
    let mut ranges = Vec::new();
    let (mut start, mut prior) = (0, 1);
    for n in 0..=0x110000 {
        let width = char::from_u32(n).map(|c| c.width().unwrap_or(0)).unwrap_or(1);
        if prior != width {
            if prior != 1 {
                ranges.push(format!("    {}, {}, {}", start, n - 1, prior));
            }
            start = n;
            prior = width;
        }
    }
    println!("package csvtool\n// xsv unicode-width 0.1.4 via gen_width.rs. See WIDTH-LICENSE.txt.");
    println!("fun widths(): Array<Int> = arrayOf(\n{}\n)", ranges.join(",\n"));
}
