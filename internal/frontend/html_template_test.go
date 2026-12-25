package frontend_test

import (
	"errors"
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/frontend"
)

// An `Html` literal is read as an HTML template when the program is checked
// (spec §18 *HTML templates*): its markup errors are reported at their
// character in the literal, and a slot value with no rendering where it
// stands is the argument check's error, with the context's help.

func htmlDiagnostics(t *testing.T, body string) frontend.Diagnostics {
	t.Helper()
	src := "import std::html.Html\n\nfn page(name: String, n: Int, h: Html) -> Html\n" + body + "\nend\n"
	err := checkSource(t, src)
	if err == nil {
		return nil
	}
	var all frontend.Diagnostics
	if !errors.As(err, &all) {
		t.Fatalf("not diagnostics: %v", err)
	}
	// The page's parameters are each read by some cases only.
	var ds frontend.Diagnostics
	for _, d := range all {
		if !strings.Contains(d.Message, "is never read") {
			ds = append(ds, d)
		}
	}
	return ds
}

func TestHtmlTemplate_Accepted(t *testing.T) {
	for _, body := range []string{
		`    Html"<p class='${name}'>${n}</p>"`,
		`    Html"<p>${n > 0}</p>"`,
		`    Html"<a href='/u/${name}?q=${n}#${name}'>${h}</a>"`,
		`    Html"<input checked=${n > 0} title=${Some(name)}/>"`,
		`    Html"<div style='width: ${n}%'>${[h, h]}</div>"`,
		"    Html\"\"\"\n        <!DOCTYPE html>\n        <html><title>${name}</title></html>\n        \"\"\"",
		"    Html`<p>${name}</p>`",
		`    Html"<p class='a ${if n > 0 then Some(name) else None} ${Some(n)}'><title>${if n > 0 then Some(name) else None}</title></p>"`,
		`    Html"<a href='/u/${Some(name)}?q=${if n > 0 then Some(n) else None}#${Some(n)}'>x</a>"`,
		`    Html"<b style='width: ${Some(n)}%'></b>"`,
	} {
		if ds := htmlDiagnostics(t, body); len(ds) > 0 {
			t.Errorf("the front end rejects %s: %v", body, ds)
		}
	}
}

func TestHtmlTemplate_MarkupErrorsAreAtTheirCharacter(t *testing.T) {
	cases := []struct {
		body      string
		msg       string
		line, col int
	}{
		// Line 4 is the body's first line; the literal's opening quote is at
		// column 9 on a one-line literal. A slot's error is at its
		// expression.
		{`    Html"<p>${name}</div>"`, "`</div>` closes `<p>`, opened at line 4", 4, 20},
		{`    Html"<div>${name}"`, "`<div>` is not closed in this literal", 4, 10},
		{`    Html"<dvi></dvi>"`, "unknown element `<dvi>`", 4, 10},
		{`    Html"<script>${name}</script>"`, "a slot in a `<script>` element would be JavaScript", 4, 20},
		{`    Html"<a href='https://${name}/'>x</a>"`, "a slot in a URL's scheme or host cannot be escaped", 4, 29},
		{`    Html"<b class=x${name}></b>"`, "quote the attribute's value to put a slot in it", 4, 22},
		{"    Html\"\"\"\n        <div>\n          <p>${name}\n        </div>\n        \"\"\"", "`</div>` closes `<p>`, opened at line 6", 7, 9},
	}
	for _, tc := range cases {
		ds := htmlDiagnostics(t, tc.body)
		found := false
		for _, d := range ds {
			if strings.Contains(d.Message, tc.msg) {
				found = true
				if d.Line != tc.line || d.Col != tc.col {
					t.Errorf("%s: %q at %d:%d, want %d:%d", tc.body, d.Message, d.Line, d.Col, tc.line, tc.col)
				}
			}
		}
		if !found {
			t.Errorf("%s: want %q, got %v", tc.body, tc.msg, ds)
		}
	}
}

func TestHtmlTemplate_SlotTypeErrorsSayWhatTheContextTakes(t *testing.T) {
	cases := []struct{ body, msg, help string }{
		{`    Html"<title>${h}</title>"`, "this slot takes a `Display`, and an `Html` is not one", "`<title>` and `<textarea>` hold text, not markup"},
		{`    Html"<a href='${name}'>x</a>"`, "this slot takes a `UrlValue`, and a `String` is not one", "a URL attribute's value starts with a `Url`"},
		{`    Html"<b style='${name}'></b>"`, "this slot takes a `CssValue`, and a `String` is not one", "a `style` value takes a number, or a `Css`"},
		{`    Html"<input checked=${name}>"`, "this slot takes an `OptionalAttribute`, and a `String` is not one", "pass a `Bool` or an `Option<String>`"},
		{`    Html"<p>${Some(n > 0)}</p>"`, "element content does not show an `Option<Bool>`", "unwrap it; an `Option` of a `ToHtml` value shows its value"},
		{`    Html"<p>${[name]}</p>"`, "element content does not show a `List<String>`", "render its elements with `Html.each`"},
		{`    Html"<p>${(n, n)}</p>"`, "element content does not show a `(Int, Int)`", "put each part in a slot of its own"},
		{`    Html"<p class='${Some(Some(n))}'></p>"`, "this slot does not show an `Option<Option<Int>>`", "flatten it with `Option.flatten`"},
		{`    Html"<p class='${Some(h)}'></p>"`, "this slot takes a `Display`, and an `Option<Html>` is not one", "or an `Option` of one, which writes nothing for `None`"},
		{`    Html"<p>${fn x: Int -> x}</p>"`, "this slot takes a `ToHtml` or a `Display`, and a `(Int) -> Int` is neither", "or any other `Display` value, escaped as text"},
	}
	for _, tc := range cases {
		ds := htmlDiagnostics(t, tc.body)
		found := false
		for _, d := range ds {
			if strings.Contains(d.Message, tc.msg) {
				found = true
				if len(d.Hints) != 1 || !strings.Contains(d.Hints[0], tc.help) {
					t.Errorf("%s: help %q, want %q", tc.body, d.Hints, tc.help)
				}
			}
		}
		if !found {
			t.Errorf("%s: want %q, got %s", tc.body, tc.msg, fmt.Sprint(ds))
		}
	}
}

// A value known only as a `Display`, through the interface or a type
// parameter's bound, may hold an `Option` or a collection, so element
// content refuses it. One known as a `ToHtml` renders itself, and a context
// that takes a `Display` takes either.
func TestHtmlTemplate_ElementContentRefusesAValueKnownOnlyAsDisplay(t *testing.T) {
	const unknown = "take a `ToHtml`, or write it as text first, `\"${...}\"`"
	const neither = "or any other `Display` value, escaped as text"
	cases := []struct{ sig, body, msg, help string }{
		{"cell(x: Display) -> Html", `Html"<td>${x}</td>"`, "element content does not show a `Display`", unknown},
		{"cell<T>(x: T) -> Html where T: Display", `Html"<td>${x}</td>"`, "element content does not show a `T`", unknown},
		{"cell(x: Option<Display>) -> Html", `Html"<td>${x}</td>"`, "element content does not show an `Option<Display>`", "unwrap it"},
		{"cell(x: Named) -> Html", `Html"<td>${x}</td>"`, "this slot takes a `ToHtml` or a `Display`, and a `Named` is neither", neither},
		{"cell<T>(x: T) -> Html", `Html"<td>${x}</td>"`, "this slot takes a `ToHtml` or a `Display`, and a `T` is neither", neither},

		{"cell(x: Display) -> Html", `Html"<td title='${x}'></td>"`, "", ""},
		{"cell(x: Display) -> Html", `Html"<a href='/p/${x}'>x</a>"`, "", ""},
		{"cell(x: Display) -> Html", `Html"<td>${"${x}"}</td>"`, "", ""},
		{"cell(x: ToHtml) -> Html", `Html"<td>${x}</td>"`, "", ""},
		{"cell<T>(x: T) -> Html where T: ToHtml", `Html"<td>${x}</td>"`, "", ""},
		{"cell(x: Int) -> Html", `Html"<td>${x}</td>"`, "", ""},
		{"cell(x: Bool) -> Html", `Html"<td>${x}</td>"`, "", ""},
	}
	for _, tc := range cases {
		src := `import std::html.{Html, ToHtml}

pub interface Named
    fn name(value: self) -> String
end

pub fn plain(x: ToHtml) -> Html
    Html"<p>${x}</p>"
end

pub fn ` + tc.sig + "\n    " + tc.body + "\nend\n"
		err := checkSource(t, src)
		if tc.msg == "" {
			if err != nil {
				t.Errorf("fn %s: %s is refused: %v", tc.sig, tc.body, err)
			}
			continue
		}
		var ds frontend.Diagnostics
		if !errors.As(err, &ds) {
			t.Errorf("fn %s: %s: want %q, got %v", tc.sig, tc.body, tc.msg, err)
			continue
		}
		if len(ds) != 1 || !strings.Contains(ds[0].Message, tc.msg) || len(ds[0].Hints) != 1 || !strings.Contains(ds[0].Hints[0], tc.help) {
			t.Errorf("fn %s: %s: want one error %q with help %q, got %+v", tc.sig, tc.body, tc.msg, tc.help, ds)
		}
	}
}

// A type of the program's own named Html is an ordinary typed-literal
// prefix: its literal goes to its own handler, not to the template reader.
func TestHtmlTemplate_AProgramsOwnHtmlIsAnOrdinaryPrefix(t *testing.T) {
	src := `import std::literals.{Fragment, Literal}

type Html String end

impl Literal<String, Html> for Html
    fn from_fragments(fragments: List<Fragment<String>>) -> Html
        Html("${Iter.count(fragments)}")
    end
end

fn main()
    _ = Html"<p>${"x"}"
end
`
	if err := checkSource(t, src); err != nil {
		t.Fatalf("the front end rejects a program's own Html prefix: %v", err)
	}
}
