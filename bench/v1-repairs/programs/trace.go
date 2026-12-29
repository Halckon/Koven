// The pinned timer example supplies initModel and its original Update.
// Drive it with deterministic messages instead of relying on scheduler jitter.
package main

import (
	"bufio"
	"fmt"
	"os"
	"strings"
	"time"

	"charm.land/bubbles/v2/timer"
	tea "charm.land/bubbletea/v2"
)

func step(m model, msg tea.Msg) model {
	next, cmd := m.Update(msg)
	m = next.(model)
	if key, ok := msg.(tea.KeyPressMsg); ok && key.Code == 's' && cmd != nil {
		next, _ = m.Update(cmd())
		m = next.(model)
	}
	if m.timer.Timedout() && !m.quitting {
		next, _ = m.Update(timer.TimeoutMsg{})
		m = next.(model)
	}
	return m
}
func main() {
	scanner := bufio.NewScanner(os.Stdin)
	for scanner.Scan() {
		m := initModel()
		for _, op := range strings.Fields(scanner.Text()) {
			if m.quitting {
				break
			}
			switch op {
			case "tick":
				m = step(m, timer.TickMsg{})
			case "other":
				m = step(m, timer.TickMsg{ID: m.timer.ID() + 1})
			case "ctrl+c":
				m = step(m, tea.KeyPressMsg{Code: 'c', Mod: tea.ModCtrl})
			default:
				m = step(m, tea.KeyPressMsg{Code: rune(op[0]), Text: op})
			}
			fmt.Println(int64(m.timer.Timeout/time.Millisecond), m.timer.Running(), m.quitting, m.timer.View())
		}
	}
	if err := scanner.Err(); err != nil {
		panic(err)
	}
}
