package vmhost_test

import "testing"

// A derived FromJson for a validated struct builds the struct through its
// `option_from` (spec §12 *Derive*, §4 *Subtypes*): fields that break the rule
// are the shape error a subtype's read answers, at the top, in a field, a
// list element, an anonymous struct, an enum that embeds the struct, and
// where a field's default completes the value. Fields that keep the rule
// read as before.
func TestRun_DerivedFromJsonChecksAValidatedStructsRule(t *testing.T) {
	out := runOutput(t, `import
    std::io
    std::json.{FromJson, Json}
end

struct Span
    lo: Int
    hi: Int
    when fn s -> s.lo <= s.hi
end

derive FromJson for Span

struct Window
    lo:    Int
    hi:    Int = 10
    label: String = "w"
    when fn w -> w.lo <= w.hi
end

derive FromJson for Window

struct Holder
    name: String
    span: Span
end

derive FromJson for Holder

enum Shape
    embeds Span
    Dot
end

derive FromJson for Shape

fn show<T>(r: Result<T, Json.Error>) -> String where T: Debug
    case r
        Ok(v)  -> "Ok(${Debug.inspect(v)})"
        Err(e) -> "Err(${e})"
    end
end

fn main()
    io.print(show(Json.decode_as<Span>("{\"lo\": 1, \"hi\": 2}")))
    io.print(show(Json.decode_as<Span>("{\"lo\": 3, \"hi\": 2}")))
    io.print(show(Json.decode_as<Holder>("{\"name\": \"a\", \"span\": {\"lo\": 3, \"hi\": 2}}")))
    io.print(show(Json.decode_as<List<Span>>("[{\"lo\": 1, \"hi\": 2}, {\"lo\": 3, \"hi\": 2}]")))
    io.print(show(Json.decode_as<{at: Span}>("{\"at\": {\"lo\": 3, \"hi\": 2}}")))
    io.print(show(Json.decode_as<Shape>("{\"Span\": {\"lo\": 3, \"hi\": 2}}")))
    io.print(show(Json.decode_as<Window>("{\"lo\": 3}")))
    io.print(show(Json.decode_as<Window>("{\"lo\": 30}")))
    io.print(show(Json.decode_as<Window>("{\"lo\": 30, \"hi\": 40, \"label\": \"x\"}")))
    broken = FromJson.from_json<Span>(Json.Obj{"lo" => Json.Int(5), "hi" => Json.Int(1)})
    io.print(Debug.inspect(Result.ok?(broken)))
end
`)
	want := "Ok(Span{lo: 1, hi: 2})\n" +
		"Err(expected Span, got object)\n" +
		"Err(span: expected Span, got object)\n" +
		"Err([1]: expected Span, got object)\n" +
		"Err(at: expected Span, got object)\n" +
		"Err(Span: expected Span, got object)\n" +
		"Ok(Window{lo: 3, hi: 10, label: \"w\"})\n" +
		"Err(expected Window, got object)\n" +
		"Ok(Window{lo: 30, hi: 40, label: \"x\"})\n" +
		"False\n"
	if out != want {
		t.Fatalf("got:\n%s\nwant:\n%s", out, want)
	}
}
