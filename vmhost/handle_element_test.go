package vmhost

import (
	"bytes"
	"context"
	"strings"
	"testing"
)

// A task's element may be a recursive type whose cycle runs through plain
// fields, `P{q: List<Q>}` and `Q{p: List<P>}`: the check that the element
// ends (irReachesNominalHandle) stops at a declaration already on its path
// and refuses only a handle that leads back, so a struct with a field
// `Task<P>` is inside the value domain. The second program awaits a value
// of the cycle through the field.
func TestHandleElement_MutuallyRecursiveTypesLowerAndRun(t *testing.T) {
	const decls = `
struct P
    q: List<Q>
end

struct Q
    p: List<P>
end

struct WP
    t: Task<P>
end
`
	for _, c := range []struct{ name, src, want string }{
		{"a struct field", `import
    std::io
    std::tasks.Task
end
` + decls + `
fn main()
    concurrent scope
        w = WP{t: Task.spawn(scope, fn -> P{q: []})}
        _ = Task.await(w.t)
    end
    io.print("ok")
end
`, "ok\n"},
		{"a value awaited", `import
    std::io
    std::tasks.Task
end
` + decls + `
fn main()
    n =
        concurrent scope
            w = WP{t: Task.spawn(scope, fn -> P{q: [Q{p: []}, Q{p: [P{q: []}]}]})}
            List.length(Task.await(w.t).q)
        end
    io.print(n)
end
`, "2\n"},
	} {
		t.Run(c.name, func(t *testing.T) {
			p, err := LoadSource("main.nomi", c.src)
			if err != nil {
				t.Fatalf("load: %v", err)
			}
			if u := p.Unsupported(); u != nil {
				t.Fatalf("the program does not lower: %v", u)
			}
			var out bytes.Buffer
			if err := p.Run(context.Background(), &out, nil, false); err != nil {
				t.Fatalf("run: %v\n%s", err, out.String())
			}
			if out.String() != c.want {
				t.Fatalf("output %q, want %q", out.String(), c.want)
			}
		})
	}
}

// A task's element may nest declarations as deep as the program writes
// them. The check that a handle's element ends (irHandleElemEnds) walks the
// declarations the element reaches and stops at one already on its path;
// a depth past which it answered no put such a struct outside the value
// domain, so a local binding of it was a body that was not supported. Here
// the element is a list of tuples of a struct whose field is a struct
// holding a task of a struct four declarations deep: a pool of
// connections, each with its state computed by a task.
func TestHandleElement_DeeplyNestedLowersAndRuns(t *testing.T) {
	const decls = `import
    std::io
    std::tasks.Task
end

struct Box<S>
    slot: Task<S>
end

fn size(box: Box<List<(Link, Int)>>) -> Int
    List.length(Task.await(box.slot))
end

struct S0
    a: Int
end

struct S1
    a: S0
end

struct S2
    a: S1
end

struct S3
    a: S2
end

struct Link
    io: Box<S3>
end
`
	for _, c := range []struct{ name, src string }{
		{"a nested element", decls + `
fn main()
    n =
        concurrent scope
            inner: Box<S3> = Box{slot: Task.spawn(scope, fn -> S3{a: S2{a: S1{a: S0{a: 1}}}})}
            pairs: Box<List<(Link, Int)>> = Box{slot: Task.spawn(scope, fn -> [(Link{io: inner}, 2)])}
            _ = Task.await(inner.slot)
            size(pairs)
        end
    io.print(n)
end
`},
		{"a local binding", decls + `
fn main()
    n =
        concurrent scope
            pairs: Box<List<(Link, Int)>> = Box{slot: Task.spawn(scope, fn -> [])}
            size(pairs)
        end
    io.print(n)
end
`},
	} {
		t.Run(c.name, func(t *testing.T) {
			p, err := LoadSource("main.nomi", c.src)
			if err != nil {
				t.Fatalf("load: %v", err)
			}
			if u := p.Unsupported(); u != nil {
				t.Fatalf("the program does not lower: %v", u)
			}
			var out bytes.Buffer
			if err := p.Run(context.Background(), &out, nil, false); err != nil {
				t.Fatalf("run: %v\n%s", err, out.String())
			}
			want := "1\n"
			if strings.Contains(c.name, "local") {
				want = "0\n"
			}
			if out.String() != want {
				t.Fatalf("output %q, want %q", out.String(), want)
			}
		})
	}
}
