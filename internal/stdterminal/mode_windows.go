//go:build windows

package stdterminal

import "golang.org/x/sys/windows"

// state is a console input handle's mode.
type state = uint32

// errNoModes is never returned here: this build has terminal modes.
var errNoModes error

func getState(fd uintptr) (state, error) {
	var mode uint32
	err := windows.GetConsoleMode(windows.Handle(fd), &mode)
	return mode, err
}

func setState(fd uintptr, s state) error {
	return windows.SetConsoleMode(windows.Handle(fd), s)
}

// rawState is s with echo and line input off and virtual terminal input
// on, so keys arrive as the escape sequences a Unix terminal sends.
// keepSignals leaves processed input on, so Ctrl-C still interrupts. The
// console's output mode belongs to its output handle, which raw mode does
// not change, and a console moves "\n" to the next line's start either
// way, so keepOutput changes nothing here.
func rawState(s state, keepSignals, _ bool) state {
	s &^= windows.ENABLE_ECHO_INPUT | windows.ENABLE_LINE_INPUT
	if !keepSignals {
		s &^= windows.ENABLE_PROCESSED_INPUT
	}
	return s | windows.ENABLE_VIRTUAL_TERMINAL_INPUT
}

// noEchoState is s reading lines with echo off, as a password prompt
// reads: line input and Ctrl-C stay on.
func noEchoState(s state) state {
	s &^= windows.ENABLE_ECHO_INPUT
	return s | windows.ENABLE_PROCESSED_INPUT | windows.ENABLE_LINE_INPUT
}
