// Replace only Parse/MustParse/ParseStrict in the upstream tests. No
// calendar calculations here: values cross the process boundary as RFC3339.
package cronexpr

import (
	"errors"
	"os"
	"os/exec"
	"strconv"
	"strings"
	"time"
)

type externalSchedule struct{ expr string }

func externalValidate(s string, strict bool) (*externalSchedule, error) {
	args := []string{"--validate", s}
	if strict {
		args = []string{"--strict", s}
	}
	cmd := exec.Command(os.Getenv("KOVEN_CRON"), args...)
	out, err := cmd.CombinedOutput()
	if err != nil {
		if cmd.ProcessState == nil || cmd.ProcessState.ExitCode() != 1 || len(out) == 0 {
			panic("parse probe failed: " + string(out))
		}
		return nil, errors.New(string(out))
	}
	if len(out) != 0 {
		panic("unexpected output")
	}
	return &externalSchedule{s}, nil
}
func externalParse(s string) (*externalSchedule, error)       { return externalValidate(s, false) }
func externalParseStrict(s string) (*externalSchedule, error) { return externalValidate(s, true) }
func externalMustParse(s string) *externalSchedule {
	x, err := externalParse(s)
	if err != nil {
		panic(err)
	}
	return x
}
func (e *externalSchedule) Next(t time.Time) time.Time {
	xs := e.NextN(t, 1)
	if len(xs) == 0 {
		return time.Time{}
	}
	return xs[0]
}
func (e *externalSchedule) NextN(t time.Time, n uint) []time.Time {
	cmd := exec.Command(os.Getenv("KOVEN_CRON"), "-t", t.Format(time.RFC3339), "-l", time.RFC3339, "-n", strconv.Itoa(int(n)), e.expr)
	out, err := cmd.CombinedOutput()
	if err != nil {
		panic(string(out))
	}
	lines := strings.Split(strings.TrimSuffix(string(out), "\n"), "\n")
	if !strings.HasPrefix(lines[0], "# ") {
		panic(string(out))
	}
	var times []time.Time
	for _, line := range lines[1:] {
		x, err := time.Parse(time.RFC3339, line)
		if err != nil {
			panic(err)
		}
		times = append(times, x)
	}
	return times
}
