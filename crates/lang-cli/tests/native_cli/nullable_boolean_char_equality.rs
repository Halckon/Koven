use super::assert_both_native_entries;

#[test]
fn nullable_boolean_char_equality_checks_presence_width_and_operand_effects() {
    assert_both_native_entries(
        r#"
fun booleanLeft(left: Boolean?, right: Boolean): Boolean = left == right
fun booleanRight(left: Boolean, right: Boolean?): Boolean = left != right
fun booleanBoth(left: Boolean?, right: Boolean?): Boolean = left == right
fun charLeft(left: Char?, right: Char): Boolean = left == right
fun charRight(left: Char, right: Char?): Boolean = left != right
fun charBoth(left: Char?, right: Char?): Boolean = left == right

fun reportNullableBoolean(value: Boolean?): Boolean? {
    println("optional Boolean")
    return value
}
fun reportBoolean(value: Boolean): Boolean {
    println("present Boolean")
    return value
}
fun reportNullableChar(value: Char?): Char? {
    println("optional Char")
    return value
}
fun reportChar(value: Char): Char {
    println("present Char")
    return value
}
fun early(): Boolean = reportNullableBoolean(false) == (return true)

fun snapshotBoolean(initial: Boolean?, change: Boolean): Boolean {
    var left = initial
    val same = (left) == if (change) { left = true; false } else { true }
    if (change && left != true) { error("Boolean write was lost") }
    return same
}
fun snapshotChar(right: Char?, change: Boolean): Boolean {
    var left = '𐀀'
    val same = (left) == if (change) { left = '𠀀'; right } else { right }
    if (change && left != '𠀀') { error("Char write was lost") }
    return same
}

fun main(): Unit {
    if (!booleanLeft(false, false) || booleanLeft(null, false) || booleanLeft(false, true) ||
        booleanRight(true, true) || !booleanRight(false, null) || !booleanRight(true, false) ||
        !booleanBoth(null, null) || booleanBoth(null, false) || booleanBoth(false, true)) {
        error("Boolean value or presence")
    }
    if (!charLeft('𐀀', '𐀀') || charLeft('𐀀', '𠀀') || charLeft(null, '\0') ||
        charRight('𠀀', '𠀀') || !charRight('𐀀', '𠀀') || !charRight('\0', null) ||
        !charBoth(null, null) || charBoth(null, '\0') || charBoth('𐀀', '𠀀')) {
        error("Char width or presence")
    }
    if (reportNullableBoolean(null) == reportBoolean(false)) { error("optional Boolean left") }
    if (reportChar('𐀀') == reportNullableChar(null)) { error("optional Char right") }
    if (!early() || !snapshotBoolean(false, true) || snapshotBoolean(null, true) ||
        !snapshotChar('𐀀', true) || snapshotChar(null, true)) {
        error("operand effects or snapshot")
    }
    println("nullable Boolean and Char equality")
}
"#,
        b"optional Boolean\npresent Boolean\npresent Char\noptional Char\noptional Boolean\nnullable Boolean and Char equality\n",
    );
}
