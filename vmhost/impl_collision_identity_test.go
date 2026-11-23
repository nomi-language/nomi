package vmhost_test

import (
	"bytes"
	"context"
	"path/filepath"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// An API's error type converts from two libraries' errors that are each
// called `Error`: `impl From<a.Error> for Failure` beside `impl From<b.Error>
// for Failure` are two impls, not a duplicate, and `From.from`, the type's
// own `Failure.from`, a `?` and a `where T: From<b.Error>` bound each reach
// the impl for the value's own `Error`.
func TestImplCollision_SameNamedTypeArgumentsRunTheirOwnImpls(t *testing.T) {
	got := runModule(t, map[string]string{
		"a.nomi": "pub struct Error\n    text: String\nend\n",
		"b.nomi": "pub struct Error\n    code: Int\nend\n",
		"main.nomi": `import
    std::io
    a
    b
end

enum Failure
    A a.Error
    B b.Error
end

impl From<a.Error> for Failure
    fn from(e: a.Error) -> Failure
        Failure.A(e)
    end
end

impl From<b.Error> for Failure
    fn from(e: b.Error) -> Failure
        Failure.B(e)
    end
end

fn fail_a() -> Result<Int, a.Error>
    Err(a.Error{text: "x"})
end

fn fail_b() -> Result<Int, b.Error>
    Err(b.Error{code: 7})
end

fn via(first: Bool) -> Result<Int, Failure>
    n = if first then fail_a()? else fail_b()?
    Ok(n)
end

fn convert<T>(e: b.Error) -> T where T: From<b.Error>
    T.from(e)
end

fn name(f: Failure) -> String
    case f
        .A(e) -> "a ${e.text}"
        .B(e) -> "b ${e.code}"
    end
end

fn shown(r: Result<Int, Failure>) -> String
    case r
        Ok(_) -> "ok"
        Err(f) -> name(f)
    end
end

fn main()
    io.print(name(From.from(a.Error{text: "one"})))
    io.print(name(From.from(b.Error{code: 2})))
    io.print(name(Failure.from(a.Error{text: "three"})))
    io.print(name(Failure.from(b.Error{code: 4})))
    io.print(shown(via(True)))
    io.print(shown(via(False)))
    f: Failure = convert(b.Error{code: 5})
    io.print(name(f))
end
`,
	})
	if want := "a one\nb 2\na three\nb 4\na x\nb 7\nb 5\n"; got != want {
		t.Errorf("printed %q, want %q", got, want)
	}
}

// Two dependencies of a project, each declaring `Error` in its own
// `errors.nomi`, and a module of the project converting from both.
func TestImplCollision_TwoDependenciesErrorsConvertApart(t *testing.T) {
	dir := t.TempDir()
	writeFiles(t, dir, map[string]string{
		"sqlish/nomi.toml":    "[module]\nname = \"sqlish\"\n",
		"sqlish/errors.nomi":  "pub struct Error\n    text: String\nend\n",
		"httpish/nomi.toml":   "[module]\nname = \"httpish\"\n",
		"httpish/errors.nomi": "pub struct Error\n    code: Int\nend\n",
		"app/nomi.toml": `[module]
name = "app"
entry_points = ["main"]

[dependencies]
sqlish = { dir = "../sqlish" }
httpish = { dir = "../httpish" }
`,
		"app/api/errors.nomi": `import
    sqlish
    httpish
end

pub enum ApiError
    Db sqlish::errors.Error
    Web httpish::errors.Error
end

impl From<sqlish::errors.Error> for ApiError
    fn from(e: sqlish::errors.Error) -> ApiError
        ApiError.Db(e)
    end
end

impl From<httpish::errors.Error> for ApiError
    fn from(e: httpish::errors.Error) -> ApiError
        ApiError.Web(e)
    end
end

pub fn name(e: ApiError) -> String
    case e
        .Db(d) -> "db ${d.text}"
        .Web(w) -> "web ${w.code}"
    end
end
`,
		"app/main.nomi": `import
    std::io
    sqlish
    httpish
    app::api::errors.{self, ApiError}
end

fn query() -> Result<Int, sqlish::errors.Error>
    Err(sqlish::errors.Error{text: "gone"})
end

fn fetch() -> Result<Int, httpish::errors.Error>
    Err(httpish::errors.Error{code: 404})
end

fn handler(db: Bool) -> Result<Int, ApiError>
    n = if db then query()? else fetch()?
    Ok(n)
end

fn shown(r: Result<Int, ApiError>) -> String
    case r
        Ok(_) -> "ok"
        Err(e) -> errors.name(e)
    end
end

fn main()
    io.print(shown(handler(True)))
    io.print(shown(handler(False)))
end
`,
	})
	p, err := vmhost.Load(filepath.Join(dir, "app", "main.nomi"))
	if err != nil {
		t.Fatalf("the front end refuses this program: %v", err)
	}
	var out bytes.Buffer
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run: %v\n%s", err, out.String())
	}
	if want := "db gone\nweb 404\n"; out.String() != want {
		t.Errorf("printed %q, want %q", out.String(), want)
	}
}
