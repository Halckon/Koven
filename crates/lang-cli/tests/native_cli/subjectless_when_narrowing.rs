//! SPEC-1340：无主体 `when` 条件窄化端到端 native 验收。
use super::assert_both_native_entries;

#[test]
fn subjectless_when_narrows_copyable_and_move_only_end_to_end() {
    let source = r#"
class Boxed(val value: Int)
enum class Item {
    Empty,
    Hold(label: String)
}

fun copyableArm(x: Int?): Int = when {
    x != null -> x + 1
    else -> -1
}

fun copyableElseAndLater(x: Int?, flag: Boolean): Int = when {
    x == null -> -1
    flag -> x + 10
    else -> x + 20
}

fun copyableFallthrough(x: Int?): Int {
    when {
        x == null -> return -1
    }
    return x + 100
}

fun borrowedString(s: String?, flag: Boolean): Unit {
    when {
        s != null && flag -> println("hit:" + s)
        s == null -> println("null")
        else -> println("else:" + s)
    }
}

fun borrowedStringFallthrough(s: String?, flag: Boolean): Unit {
    when {
        s == null -> return
        flag -> println("arm:" + s)
        else -> println("other:" + s)
    }
    println("after:" + s)
}

fun ownedString(own s: String?): Unit {
    when {
        s != null -> println("own:" + s)
        else -> println("own:null")
    }
}

fun ownedStringFallthrough(own s: String?): Unit {
    when {
        s == null -> return
    }
    println("own-after:" + s)
}

fun borrowedClass(b: Boxed?): Int = when {
    b != null -> b.value
    else -> -1
}

fun enumIsArm(item: Item): Unit {
    when {
        item is Item.Hold -> println("hold:" + item.label)
        else -> println("empty")
    }
}

fun main(): Unit {
    println("${copyableArm(5)} ${copyableArm(null)}")
    println("${copyableElseAndLater(null, true)} ${copyableElseAndLater(2, true)} ${copyableElseAndLater(2, false)}")
    println("${copyableFallthrough(null)} ${copyableFallthrough(3)}")
    borrowedString("hi", true)
    borrowedString("hi", false)
    borrowedString(null, true)
    borrowedStringFallthrough(null, true)
    borrowedStringFallthrough("ok", true)
    borrowedStringFallthrough("ok", false)
    ownedString("moved".clone())
    ownedString(null)
    ownedStringFallthrough(null)
    ownedStringFallthrough("kept".clone())
    println("${borrowedClass(Boxed(42))} ${borrowedClass(null)}")
    enumIsArm(Item.Hold("box".clone()))
    enumIsArm(Item.Empty)
}
"#;
    assert_both_native_entries(
        source,
        b"6 -1\n-1 12 22\n-1 103\nhit:hi\nelse:hi\nnull\narm:ok\nafter:ok\nother:ok\nafter:ok\nown:moved\nown:null\nown-after:kept\n42 -1\nhold:box\nempty\n",
    );
}
