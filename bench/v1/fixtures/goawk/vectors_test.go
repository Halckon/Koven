// This test is copied into a disposable snapshot of the pinned GoAWK tree.
// Read the actual table values, after Go has interpreted escapes and flags.
// []byte fields round-trip NUL and invalid UTF-8 through JSON as base64.
package interp_test

import (
	"encoding/json"
	"fmt"
	"os"
	"runtime"
	"strings"
	"testing"

	"github.com/benhoyt/goawk/interp"
)

type vector struct {
	Group              string
	Src, Input, Output []byte
	Error              string
	Status             int
	Args               []string
	Skip               string
}

func (v *vector) configure(fn func(*interp.Config)) {
	c := &interp.Config{Vars: []string{"_var", "42"}}
	if fn != nil {
		fn(c)
	}
	for i := 0; i < len(c.Vars); i += 2 {
		v.Args = append(v.Args, "-v", c.Vars[i]+"="+c.Vars[i+1])
	}
	for i, mode := range []interp.IOMode{c.InputMode, c.OutputMode} {
		if mode == 0 {
			if (i == 0 && c.CSVInput != (interp.CSVInputConfig{})) ||
				(i == 1 && c.CSVOutput != (interp.CSVOutputConfig{})) {
				v.Skip = "invalid library configuration has no CLI equivalent"
			}
			continue
		}
		flag, sep := "-i", c.CSVInput.Separator
		if i == 1 {
			flag, sep = "-o", c.CSVOutput.Separator
		}
		s := "csv"
		if mode == interp.TSVMode {
			s = "tsv"
		}
		if sep != 0 {
			s += " separator=" + string(sep)
		}
		if i == 0 {
			if c.CSVInput.Comment != 0 {
				s += " comment=" + string(c.CSVInput.Comment)
			}
			if c.CSVInput.Header {
				s += " header"
			}
		}
		v.Args = append(v.Args, flag, s)
	}
	if c.NewlineOutput == interp.CRLFNewlineMode {
		v.Args = append(v.Args, "-N", "crlf")
	}
	if c.NewlineOutput == interp.RawNewlineMode {
		v.Args = append(v.Args, "-N", "raw")
	}
}

func TestV1Vectors(t *testing.T) {
	var rows []vector
	{
		// DECLARATIONS:TestInterp
		for _, tc := range tests {
			v := vector{Group: "interp", Src: []byte(tc.src), Input: []byte(tc.in), Output: []byte(tc.out), Error: tc.err}
			if enabled, ok := tc.Flags()[runtime.GOOS]; ok && !enabled {
				v.Skip = "excluded on " + runtime.GOOS
			}
			v.configure(nil)
			rows = append(rows, v)
		}
	}
	{
		// DECLARATIONS:TestCharsMode
		for _, tc := range tests {
			v := vector{Group: "chars", Src: []byte(tc.src), Input: []byte(tc.in), Output: []byte(tc.out), Args: []string{"-c"}}
			v.configure(nil)
			rows = append(rows, v)
		}
	}
	{
		// DECLARATIONS:TestExit
		for _, tc := range tests {
			rows = append(rows, vector{Group: "exit", Src: []byte(tc.src), Input: []byte("line\n"), Output: []byte(tc.out), Status: tc.status})
		}
	}
	for _, tc := range csvTests {
		v := vector{Group: "csv", Src: []byte(tc.src), Input: []byte(tc.in), Output: []byte(tc.out), Error: tc.err}
		v.configure(tc.configure)
		rows = append(rows, v)
	}
	for _, tc := range newlineTests {
		v := vector{Group: "newline", Src: []byte(tc.src), Input: []byte(tc.in), Output: []byte(tc.out), Error: tc.err}
		v.configure(tc.configure)
		rows = append(rows, v)
	}
	data, err := json.Marshal(rows)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(os.Getenv("KOVEN_VECTORS"), data, 0600); err != nil {
		t.Fatal(err)
	}
}
