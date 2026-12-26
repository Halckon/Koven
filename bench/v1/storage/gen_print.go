//go:build ignore

// go run gen_print.go > src/bolt/graphic.ko
// Keep the same Unicode tables as bbolt's unicode.IsPrint test.
package main

import (
	"fmt"
	"unicode"
)

func main() {
	fmt.Println("package bolt")
	fmt.Println("// Go Unicode", unicode.Version, "inclusive printable ranges above ASCII.")
	fmt.Println("// Generated with storage/gen_print.go, license in text/GO-LICENSE.txt.")
	fmt.Print("fun printableRanges(): Array<Int> = arrayOf(")
	n := 0
	for c := rune(128); c <= unicode.MaxRune; c++ {
		if !unicode.IsPrint(c) {
			continue
		}
		start := c
		for unicode.IsPrint(c + 1) {
			c++
		}
		if n != 0 {
			fmt.Print(",")
		}
		if n%6 == 0 {
			fmt.Print("\n   ")
		}
		fmt.Printf(" %d,%d", start, c)
		n++
	}
	fmt.Println("\n)")
}
