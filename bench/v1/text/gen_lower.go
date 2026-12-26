//go:build ignore

// Run "go run gen_lower.go >src/runes/lower.ko" with the same Go as simple.go.
// "go run gen_lower.go upper >src/runes/upper.ko" generates uppercase for AWK.
// Encode simple case mappings in sorted ranges with stride 1 or 2.
package main

import (
	"fmt"
	"os"
	"unicode"
)

func main() {
	name, kind, mapping := "lower", "ToLower", unicode.ToLower
	if len(os.Args) > 1 && os.Args[1] == "upper" {
		name, kind, mapping = "upper", "ToUpper", unicode.ToUpper
	}
	fmt.Println("package runes")
	fmt.Println("// Unicode", unicode.Version, "from Go unicode."+kind+". Columns: start, end, stride, delta.")
	fmt.Println("public fun " + name + "Ranges(): Array<Int> = arrayOf(")
	sep := ""
	for c := rune(128); c <= unicode.MaxRune; c++ {
		delta := mapping(c) - c
		if delta == 0 {
			continue
		}
		step := rune(1)
		if mapping(c+1) == c+1 && mapping(c+2) == c+2+delta {
			step = 2
		}
		start := c
		for mapping(c+step) == c+step+delta && (step == 1 || mapping(c+1) == c+1) {
			c += step
		}
		fmt.Printf("%s    %d, %d, %d, %d", sep, start, c, step, delta)
		sep = ",\n"
	}
	fmt.Println("\n)")
}
