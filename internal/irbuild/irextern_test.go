package irbuild

import (
	"os"
	"path/filepath"
	"testing"
)

func TestIRExtern_TourRegexLiterals(t *testing.T) {
	verifyLambdaProgram(t, "import\n  std::regex.Regex\nend\n\nfn main() -> Result<Unit, String>\n  digits = Regex`\\d+`\n  prefixed = try Regex\"room ${Regex.pattern(digits)}\"\n  text = \"room 42, floor 7\"\n\n  dbg Regex.pattern(digits)\n  dbg String.contains?(text, digits)\n  dbg String.find(text, digits)\n  dbg String.find_all(text, digits)\n  dbg String.contains?(text, prefixed)\n\n  Ok(Unit)\nend\n", "dbg line 10: Regex.pattern(digits) = \"\\\\d+\"\ndbg line 11: String.contains?(text, digits) = True\ndbg line 12: String.find(text, digits) = Some(\"42\")\ndbg line 13: String.find_all(text, digits) = [\"42\", \"7\"]\ndbg line 14: String.contains?(text, prefixed) = True\n")
}

// A `?` in main leaves main with the Err, which fails the run: the error on
// stderr, exit 1, and nothing after the `?` runs.
func TestIRExtern_RegexHandlesAndErrors(t *testing.T) {
	path := filepath.Join(t.TempDir(), "main.nomi")
	src := `import
  std::io
  std::regex.Regex
end

fn words<C>(re: Regex<C>, text: String) -> List<String>
  String.split(text, re)
end

fn compiled(pattern: String) -> Result<Regex<List<Option<String>>>, String>
  re = try Regex.compile(pattern)
  Ok(re)
end

fn main() -> Result<Unit, String>
  spaces = try compiled("\\s+")
  dbg words(spaces, "a b  c")
  dbg String.replace("a b  c", spaces, "_")
  dbg String.find("none", spaces)
  case compiled("(")
    Ok(_) -> io.print("compiled")
    Err(e) -> io.print(e)
  end
  io.print("before")
  _ = try compiled("[")
  io.print("unreachable")
  Ok(Unit)
end
`
	if err := os.WriteFile(path, []byte(src), 0600); err != nil {
		t.Fatal(err)
	}
	want := "dbg line 17: words(spaces, \"a b  c\") = [\"a\", \"b\", \"c\"]\ndbg line 18: String.replace(\"a b  c\", spaces, \"_\") = \"a_b_c\"\ndbg line 19: String.find(\"none\", spaces) = None\nerror parsing regexp: missing closing ): `(`\nbefore\n"
	wantErr := "error: error parsing regexp: missing closing ]: `[`\n"
	if got := vmReference(path); got.stdout != want || got.stderr != wantErr || got.exit != 1 {
		t.Fatalf("vm command: %s; want stdout %q, stderr %q, exit 1", got, want, wantErr)
	}
}
