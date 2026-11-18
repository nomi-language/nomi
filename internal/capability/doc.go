// Package capability is the one rule that names an outside call and the one
// check that holds outside calls to a list of names, shared by everything
// that holds a program to one: nomi.toml's [capabilities] lists and an
// embedding host's list in vmhost, and a host's list in vmrunner, which
// links no front end. It imports nothing of the compiler's, so the checker
// (which validates nomi.toml's lists), vmhost and vmrunner all call it.
//
// An outside call is what internal/vm's reach walk reports
// (vm.ReachedOutsideCalls): a call that acts on or reads from anything
// outside the machine. Its name is the std module the code outside std
// called, as an import writes it (`std::fs`); for a crossing no std module
// declares, `go:` and the Go import path of the `gopkg` its declaration
// names, when the caller can read that from source, and otherwise `host:`
// and the crossing's key. A compiled image records no Go import path, so a
// runner names a Go binding by its key.
//
// How a refusal reads is shared too: Message is its headline, HostAddHint
// and RemoveHint its help, and vm.ReachText says how the walk reached the
// call. vmhost renders them as diagnostics at the call's source; vmrunner,
// which has no source, renders them at the file and line the image records.
package capability
