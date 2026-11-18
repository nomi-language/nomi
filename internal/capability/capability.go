package capability

import (
	"fmt"
	"slices"
	"sort"
	"strings"
)

// Name is the name of an outside call whose code called the std module std
// (as an import names it after `std::`, "" for none), whose crossing binds
// the Go package goPath ("" when unknown or none), and whose crossing's key
// is key, as a reader knows it (hostadapt.DisplayName).
func Name(std, goPath, key string) string {
	if std != "" {
		return "std::" + std
	}
	if goPath != "" {
		return "go:" + goPath
	}
	return "host:" + key
}

// NameProblem is what is wrong with the form of name as an entry in a
// [capabilities] list, or "": `std::` and a module, or `go:` and a Go
// import path.
func NameProblem(name string) string {
	switch {
	case strings.HasPrefix(name, "host:"):
		return "names a function an embedding Go program supplies, which only that program can allow"
	case strings.HasPrefix(name, "std::"):
		if rest := strings.TrimPrefix(name, "std::"); rest == "" || strings.ContainsAny(rest, " /.") {
			return "is not a std module; write one as an import does, such as \"std::fs\""
		}
		return ""
	case strings.HasPrefix(name, "go:"):
		if rest := strings.TrimPrefix(name, "go:"); rest == "" || strings.ContainsAny(rest, " \\") {
			return "is not a Go import path; write one as a `gopkg` declaration does, such as \"go:github.com/jackc/pgx/v5\""
		}
		return ""
	}
	return "is neither a std module (\"std::fs\") nor a Go package (\"go:<import path>\")"
}

// Allows reports whether list allows an outside call named name.
func Allows(list []string, name string) bool {
	return slices.Contains(list, name)
}

// CheckHostList is what is wrong with names, the list a host passes as api
// (`vmhost.WithCapabilities`), or nil. A name listed twice is wrong; a
// `host:` name is right when a host table the host passes with tables
// (`vmhost.WithHosts`) answers its key, and keys answers those keys; any
// other name is held to what an entry of nomi.toml's lists is held to:
// NameProblem's form, and then unknown, which answers what is wrong with a
// name of the right form that names nothing a list can allow ("" when it
// names something), with a hint.
func CheckHostList(api, tables string, names []string, keys func() (map[string]bool, error), unknown func(name string) (problem, hint string)) error {
	var answered []string
	keysRead := false
	seen := map[string]bool{}
	for _, name := range names {
		if seen[name] {
			return fmt.Errorf("%s lists %s twice", api, name)
		}
		seen[name] = true
		if strings.HasPrefix(name, "host:") {
			if !keysRead {
				got, err := keys()
				if err != nil {
					return err
				}
				for k := range got {
					answered = append(answered, "host:"+k)
				}
				sort.Strings(answered)
				keysRead = true
			}
			if slices.Contains(answered, name) {
				continue
			}
			hint := "no table is passed with " + tables
			if len(answered) > 0 {
				hint = "its tables answer " + strings.Join(answered, ", ")
			}
			return fmt.Errorf("%s names %s, which no table passed with %s answers (%s)", api, name, tables, hint)
		}
		if problem := NameProblem(name); problem != "" {
			return fmt.Errorf("%s: %q %s", api, name, problem)
		}
		if problem, hint := unknown(name); problem != "" {
			return fmt.Errorf("%s names %s, %s (%s)", api, name, problem, hint)
		}
	}
	return nil
}

// Message is the headline of a refusal: who reaches name ("this program
// reaches"), and what holder's list ("the host", "nomi.toml") allows,
// them naming who it allows it to (" it", " them", or ""): only the names
// in allowed, or nothing outside the program.
func Message(who, name, holder, them string, allowed []string) string {
	allows := fmt.Sprintf("%s allows%s only %s", holder, them, strings.Join(allowed, ", "))
	if len(allowed) == 0 {
		allows = fmt.Sprintf("%s allows%s nothing outside the program", holder, them)
	}
	return fmt.Sprintf("%s %s, and %s", who, name, allows)
}

// HostAddHint is the help for a call over a host's list: add name to the
// names the host passes to api.
func HostAddHint(name, api string) string {
	return fmt.Sprintf("add %q to the names the host passes to %s", name, api)
}

// RemoveHint is the other way out of a refusal: remove the call, or for a
// boot's Startup (boot), have the boot take none.
func RemoveHint(boot bool) string {
	if boot {
		return "have the boot take no Startup"
	}
	return "remove the call"
}
