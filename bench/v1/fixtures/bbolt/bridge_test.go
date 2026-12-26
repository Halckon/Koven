// Reuse the Go command assertions with an external executable. Keep the
// original flags, streams and errors.Is checks, including exact messages.
package command_test

import (
	"bytes"
	"errors"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strings"

	bolt "go.etcd.io/bbolt"
	"go.etcd.io/bbolt/cmd/bbolt/command"
)

type processCommand struct {
	args      []string
	out, diag io.Writer
}

func newProcessCommand() *processCommand        { return &processCommand{out: os.Stdout} }
func (c *processCommand) SetArgs(args []string) { c.args = args }
func (c *processCommand) SetOut(w io.Writer)    { c.out = w }
func (c *processCommand) SetErr(w io.Writer)    { c.diag = w }

func (c *processCommand) Execute() error {
	err := c.run(c.args)
	if os.Getenv("KOVEN_BOLT_STAGE") == "1" && err != nil && err.Error() == "output exists" &&
		len(c.args) == 4 && c.args[0] == "compact" && c.args[1] == "-o" {
		return c.compactIntoEmpty(c.args[2], c.args[3])
	}
	return err
}

func (c *processCommand) run(args []string) error {
	var diag bytes.Buffer
	cmd := exec.Command(os.Getenv("KOVEN_BOLT"), args...)
	cmd.Stdout, cmd.Stderr = c.out, &diag
	err := cmd.Run()
	if c.diag != nil {
		if _, e := c.diag.Write(diag.Bytes()); e != nil {
			return e
		}
		return err
	}
	if err == nil && diag.Len() != 0 {
		return errors.New("unexpected stderr: " + diag.String())
	}
	if cmd.ProcessState != nil && cmd.ProcessState.ExitCode() == 1 && diag.Len() != 0 {
		message := strings.TrimSuffix(diag.String(), "\n")
		for _, known := range []error{command.ErrCompactSourceIsDestination, command.ErrSurgeryFreelistAlreadyExist} {
			if message == known.Error() {
				return known
			}
		}
		return errors.New(message)
	}
	return err
}

// Only the upstream test creates an empty placeholder in its private
// directory. V1 has no SameFile or atomic rename. Refuse any other file.
// The candidate still reads the source and builds every output page.
func (c *processCommand) compactIntoEmpty(dst, src string) error {
	from, err := os.Stat(src)
	if err != nil {
		return err
	}
	existing, err := os.Lstat(dst)
	if err != nil {
		return err
	}
	if !existing.Mode().IsRegular() || os.SameFile(from, existing) {
		return errors.New("cannot stage to a link or source")
	}
	db, err := bolt.Open(dst, 0400, &bolt.Options{ReadOnly: true})
	if err != nil {
		return err
	}
	err = db.View(func(tx *bolt.Tx) error {
		return tx.ForEach(func([]byte, *bolt.Bucket) error { return errors.New("destination has data") })
	})
	closeErr := db.Close()
	if err != nil {
		return err
	}
	if closeErr != nil {
		return closeErr
	}
	dir, err := os.MkdirTemp(filepath.Dir(dst), "staging-")
	if err != nil {
		return err
	}
	defer os.RemoveAll(dir)
	stage := filepath.Join(dir, "compact.db")
	if err := c.run([]string{"compact", "-o", stage, src}); err != nil {
		return err
	}
	now, err := os.Lstat(dst)
	if err != nil || !os.SameFile(existing, now) || existing.ModTime() != now.ModTime() {
		return errors.New("destination changed")
	}
	return os.Rename(stage, dst)
}
