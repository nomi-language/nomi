package vmhost_test

import (
	"bytes"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// A map binding whose pattern binds a name already in scope runs, and a
// map pattern's key sees the names in scope before the pattern, never one the
// pattern binds, as the checker resolves it. In `%{"mode" => a, a => b}` the
// second key is the `a` bound before the pattern ("host"), so b is the host's
// value, in a binding with `else`, a `case` arm and a pattern `if`. A key that names the shadowed parameter is evaluated once.
func TestRun_MapPatternKeySeesTheScopeBeforeThePattern(t *testing.T) {
	out, err := runVM(t, `import std::io

fn note(s: String) -> String
  io.print("key ${s}")
  s
end

fn constant_key(cfg: Map<String, String>)
  a = "outer"
  io.print(a)
  %{"host" => a} = cfg else
      return
  end
  io.print("constant: ${a}")
end

fn computed_key(cfg: Map<String, String>)
  a = "outer"
  io.print(a)
  %{note("host") => a} = cfg else
      return
  end
  io.print("computed: ${a}")
end

fn self_key(m: Map<String, String>)
  a = "host"
  %{a => a} = m else
      return
  end
  io.print("self key: ${a}")
end

fn later_key(m: Map<String, String>)
  a = "host"
  %{"mode" => a, a => b} = m else
      return
  end
  io.print("later key: ${a} ${b}")
end

fn param(a: String, m: Map<String, String>)
  %{note(a) => a, a => b} = m else
      return
  end
  io.print("param: ${a} ${b}")
end

fn in_case(m: Map<String, String>) -> String
  a = "host"
  case m
    %{"mode" => a, a => b} -> "case: ${a} ${b}"
    _ -> "case: no match"
  end
end

fn in_if(m: Map<String, String>) -> String
  a = "host"
  if Some(%{"mode" => a, a => b}) = Some(m) then
    "if: ${a} ${b}"
  else
    "if: no match"
  end
end

fn in_else(m: Map<String, String>) -> String
  a = "host"
  %{"mode" => a, a => b} = m else
    return "else: no match"
  end
  "else: ${a} ${b}"
end

fn main()
  cfg = %{"host" => "h1", "mode" => "debug", "debug" => "D"}
  constant_key(cfg)
  computed_key(cfg)
  self_key(cfg)
  later_key(cfg)
  param("host", cfg)
  io.print(in_case(cfg))
  io.print(in_if(cfg))
  io.print(in_else(cfg))
end
`)
	want := "outer\nconstant: h1\nouter\nkey host\ncomputed: h1\nself key: h1\nlater key: debug h1\n" +
		"key host\nparam: h1 h1\ncase: debug h1\nif: debug h1\nelse: debug h1\n"
	if err != nil || out != want {
		t.Fatalf("output %q, error %v; want %q", out, err, want)
	}
}

// A map binding with a missing key runs its else after the earlier entries'
// keys ran, and the else sees the names bound before the pattern, not the
// pattern's own.
func TestRun_MapDestructureRebindMissingKeyRunsElse(t *testing.T) {
	out, err := runVM(t, `import std::io

fn note(s: String) -> String
  io.print("key ${s}")
  s
end

fn main()
  cfg = %{"host" => "h1"}
  a = "outer"
  io.print(a)
  %{note("host") => a, note("port") => b} = cfg else
    io.print("missing: ${a}")
    return
  end
  io.print("${a} ${b}")
end
`)
	if err != nil || out != "outer\nkey host\nkey port\nmissing: outer\n" {
		t.Fatalf("output %q, error %v; want the two keys and the else", out, err)
	}
}

// In a test body, a map destructure may rebind a name the body bound, and its
// later key sees the earlier value.
func TestRun_MapDestructureRebindInATestBody(t *testing.T) {
	const name = "main_test.nomi"
	p, err := vmhost.LoadSource(name, `import std::io

test "map rebind"
  m = %{"host" => "h1", "mode" => "debug", "debug" => "D"}
  a = "host"
  io.print(a)
  assert %{"mode" => a, a => b} = m
  io.print("${a} ${b}")
  assert b == "h1"
end
`)
	if err != nil {
		t.Fatalf("the front end rejects the test: %v", err)
	}
	var buf bytes.Buffer
	rep := vmhost.NewTestReport(&buf)
	p.Test(&buf, rep, name, vmhost.TestOptions{}, func(n string) string { return vmhost.TestName(name, n) })
	rep.Summary()
	out := buf.String()
	if !strings.Contains(out, ":: map rebind\n  host\n  debug h1\n") || !strings.Contains(out, "1 passed, 0 failed") {
		t.Fatalf("want the two lines and one passing case:\n%s", out)
	}
}
