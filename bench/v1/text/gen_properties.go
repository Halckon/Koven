//go:build ignore

// Run go run gen_properties.go >src/runes/properties.ko using the Go Unicode
// tables also used by gen_lower.go. Emit maximal runs with the same bit mask.
package main

import (
	"fmt"
	"unicode"
)

func properties(c rune) int {
	flags := 0
	if unicode.IsLetter(c) {
		flags |= 1
	}
	if unicode.IsDigit(c) {
		flags |= 2
	}
	if unicode.IsSpace(c) {
		flags |= 4
	}
	if flags&3 != 0 || unicode.In(c, unicode.Nl, unicode.Other_Alphabetic,
		unicode.M, unicode.Pc, unicode.Join_Control) {
		flags |= 8
	}
	if unicode.IsNumber(c) {
		flags |= 16
	}
	return flags
}

func main() {
	fmt.Println("package runes")
	fmt.Println("// Go Unicode", unicode.Version, "from gen_properties.go. Inclusive low, high, mask (L, Nd, space, word, N).")
	fmt.Println("public fun properties(): Array<Int> = arrayOf(")
	fmt.Print("    ")
	n := 0
	for c := rune(0); c <= unicode.MaxRune; c++ {
		mask := properties(c)
		if mask == 0 {
			continue
		}
		start := c
		for properties(c+1) == mask {
			c++
		}
		if n > 0 {
			if n%4 == 0 {
				fmt.Print(",\n    ")
			} else {
				fmt.Print(", ")
			}
		}
		fmt.Printf("%d, %d, %d", start, c, mask)
		n++
	}
	fmt.Println("\n)")
}
