// Generate the exact libutf collation properties of the pinned sbase.
// cc -I"$sbase" gen_sbase.c "$sbase/libutf.a" -o "$tmp/gen_sbase"
// "$tmp/gen_sbase" >src/linesort/table.ko
#include "utf.h"

int main(void) {
    int start = 0, prior = -1, shift = 0;
    const char *sep = "";
    puts("package linesort\n// sbase 52f075d libutf via gen_sbase.c, see SBASE-LICENSE.txt.\n"
         "// start, end, mask (alphanumeric or blank, printable), simple uppercase delta.\n"
         "fun collation(): Array<Int> = arrayOf(");
    for (int i = 0; i <= Runemax + 1; ++i) {
        int mask = i > Runemax ? -1 : (isblankrune(i) || isalnumrune(i)) + 2 * !!isprintrune(i);
        int delta = i > Runemax ? 0 : toupperrune(i) - i;
        if (mask == prior && delta == shift)
            continue;
        if (prior != 2 && start < i) {
            printf("%s    %d, %d, %d, %d", sep, start, i - 1, prior, shift);
            sep = ",\n";
        }
        prior = mask;
        shift = delta;
        start = i;
    }
    puts("\n)");
    return 0;
}
