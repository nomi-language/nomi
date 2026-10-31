package vm

import "testing"

// A crossing deep in std is reported as the std function the program
// called, `fs.read_text`, whichever system's path the stdlib was loaded
// from.
func TestStdModuleOf_NamesTheModuleOnEverySystem(t *testing.T) {
	for file, want := range map[string]string{
		"std/fs.nomi":                     "fs",
		"/home/me/nomi/std/fs.nomi":       "fs",
		`D:\a\nomi\nomi\std\fs.nomi`:      "fs",
		`C:\Users\me\std/fs_testing.nomi`: "fs_testing",
		"fs.nomi":                         "fs",
	} {
		if got := stdModuleOf(file); got != want {
			t.Errorf("stdModuleOf(%q) = %q, want %q", file, got, want)
		}
	}
}
