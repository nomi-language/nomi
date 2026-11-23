package vmhost_test

import (
	"bytes"
	"context"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// embedsShapeSrc declares an `embeds` enum with a written Display and a
// Debug, a function that widens a Circle into a Shape, and a struct that
// derives Display over a Shape field.
const embedsShapeSrc = `import std::io

struct Circle
    r: Int
end

enum Shape
    embeds Circle
    Dot
end

impl Display for Shape
    fn to_string(s: Shape) -> String
        case s
            .Circle{r:} -> "shape ${r}"
            .Dot -> "dot"
        end
    end
end

struct Holder
    s: Shape
end

derive Display for Holder

fn shape(r: Int) -> Shape
    Circle{r:}
end

fn show(d: Display) -> String
    "${d}"
end
`

// A Shape that holds a Circle is the Circle at run time, and a rendering by
// shape picks a part's body by the runtime type. A Shape inside an Option,
// a Result, a derived type's field, an Option held as an interface value
// and a List of interface values still renders through Shape's written
// Display, as `Display.to_string` of the Shape does.
func TestDerivedDisplay_AnEmbedsEnumsWrittenImplRendersItsEmbeddedValues(t *testing.T) {
	got := runSourceOutput(t, embedsShapeSrc+`
fn main()
    m: Display = Some(shape(1))
    io.print(show(m))
    io.print("${Some(shape(2))}")
    io.print(Display.to_string(Some(shape(3))))
    r: Result<Shape, String> = Ok(shape(4))
    io.print("${r}")
    io.print("${Holder{s: shape(5)}}")
    xs: List<Display> = [Some(1), Some([shape(6)])]
    io.print("${xs}")
    io.print("${Some(Shape.Dot)}")
end
`)
	want := "Some(shape 1)\nSome(shape 2)\nSome(shape 3)\nOk(shape 4)\nHolder{s: shape 5}\n[Some(1), Some([shape 6])]\nSome(dot)\n"
	if got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}

// Where one rendering by shape holds a Circle as itself and a Circle a
// Shape holds, the runtime type cannot tell them apart, and the program
// is refused before it runs rather than rendering either through the
// other's body.
func TestDerivedDisplay_AnEmbeddedTypeOnItsOwnBesideTheEnumDeclines(t *testing.T) {
	src := strings.Replace(embedsShapeSrc, "enum Shape", "derive Display for Circle\n\nenum Shape", 1) + `
fn main()
    io.print("${Some((Circle{r: 1}, shape(2)))}")
end
`
	p, err := vmhost.LoadSource("main.nomi", src)
	if err != nil {
		if strings.Contains(err.Error(), "not supported yet") {
			return
		}
		t.Fatalf("the front end rejects the program: %v", err)
	}
	var out bytes.Buffer
	err = p.Run(context.Background(), &out, nil, false)
	if err == nil || !strings.Contains(err.Error(), "not supported yet") {
		t.Fatalf("run: %v, output %q; want the rendering refused as not supported yet", err, out.String())
	}
}
