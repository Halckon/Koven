// rustc -O gen_sigma.rs -o "$tmp/sigma"; "$tmp/sigma" >src/minigrep/sigma.ko
// Use the same Rust standard library as listing 12-24. One preceding
// character either supplies case context (1), transmits it (2), or
// blocks it (0). Skip characters with no effect on the generated table.
fn context(c: char) -> u8 {
    if format!("{c}Σ").to_lowercase().ends_with('ς') {
        1
    } else if format!("a{c}Σ").to_lowercase().ends_with('ς') {
        2
    } else {
        0
    }
}

fn main() {
    println!("package minigrep");
    println!("// Rust Unicode {:?} from gen_sigma.rs. Low, high, context.", char::UNICODE_VERSION);
    println!("fun contexts(): Array<Int> = arrayOf(");
    let (mut start, mut mask) = (0, 0);
    let mut ranges = Vec::new();
    for n in 0..=0x110000 {
        let next = char::from_u32(n).map(context).unwrap_or(0);
        if next != mask {
            if mask != 0 {
                ranges.push(format!("    {start}, {}, {mask}",n-1));
            }
            start = n;
            mask = next;
        }
    }
    println!("{}\n)",ranges.join(",\n"));
}
