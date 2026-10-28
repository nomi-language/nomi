package vmhost_test

import (
	"bytes"
	"context"
	"testing"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/rt"
	"github.com/nomi-language/nomi/vmhost"
)

// A project's own file named like a Go-backed std module, binding a host
// function std's module also declares, registers under the key std's row
// has (`regex.compile`). The program uses both, and both
// run: a project's crossings are named apart from std's
// (hostadapt.ProjectName), so the machine binds the project's table beside
// std's and neither answers the other's calls.
func TestHosts_AProjectFileNamedLikeAStdModuleRunsBesideIt(t *testing.T) {
	const main = `import {
    std/io
    std/regex.Regex
    regex
}

fn main() {
    io.print(regex.compile("a+"))
    io.print(Result.ok?(Regex.compile("a+")))
}
`
	files := map[string]string{
		"regex": "pub host fn compile(pattern: String) -> String\n",
	}
	table := func(*hostadapt.Env) (map[string]hostadapt.Func, error) {
		return map[string]hostadapt.Func{
			"regex.compile": func(_ *rt.Frame, args []rt.Value) (rt.Value, error) {
				return "compiled " + args[0].(string), nil
			},
		}, nil
	}
	var out bytes.Buffer
	p, err := vmhost.LoadSource("main", main, vmhost.WithVirtualFiles(files), vmhost.WithHosts(table), vmhost.WithOutput(&out))
	if err != nil {
		t.Fatal(err)
	}
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run: %v\n%s", err, out.String())
	}
	want := "compiled a+\nTrue\n"
	if out.String() != want {
		t.Errorf("printed:\n%s\nwant:\n%s", out.String(), want)
	}
}
