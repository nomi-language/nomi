package vmhost

import (
	"context"
	"errors"
	"strings"
	"testing"
)

// What the messages about a type with a rule tell the program to write
// runs: the `impl FromJson` a refused `derive FromJson` names, and the
// `option_from` capture the help for an `&N` outside a capture writes.
func TestCheckedTypeMessages_WhatTheyNameRuns(t *testing.T) {
	p, err := LoadSource("main", `import
    std::io
    std::json as js
    std::json.{FromJson, Json}
end

type Percent Int
    when fn n -> n >= 0 and n <= 100
end

impl FromJson for Percent
    fn from_json(json: Json) -> Result<Percent, Json.ShapeError>
        n = try FromJson.from_json<Int>(json)
        case Percent.option_from(n)
            Some(p) -> Ok(p)
            None    -> Err(js.shape_error_root("Percent", json))
        end
    end
end

subtype Port Int
    when fn n -> n >= 1 and n <= 65535
end

subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

fn main()
    io.inspect(Json.decode_as<Percent>("50"))
    io.inspect(Result.ok?(Json.decode_as<Percent>("150")))
    io.inspect(Iter.map([80, 0], Port.option_from) |> Iter.to_list())
    pair: (Int, Int) -> Option<Asc> = fn a, b -> Asc.option_from((a, b))
    io.inspect((pair(1, 2), pair(2, 1)))
end
`)
	if err != nil {
		t.Fatalf("the front end accepts this, and it does not load: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := "Ok(Percent(50))\nFalse\n[Some(80), None]\n(Some((1, 2)), None)\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}

// `derive FromJson` for a `type` with a rule does not load: the one error
// is at the derive and names the type, its rule and the impl to write.
func TestCheckedTypeMessages_ADerivedFromJsonIsRefusedAtTheDerive(t *testing.T) {
	_, err := LoadSource("main", `import std::json.{FromJson, Json}

type Percent Int
    when fn n -> n >= 0 and n <= 100
end

derive FromJson for Percent

fn main()
    dbg Json.decode_as<Percent>("150")
end
`)
	if err == nil {
		t.Fatal("the program loads, and its derived `from_json` would build a Percent unchecked")
	}
	var ds Diagnostics
	if !errors.As(err, &ds) {
		t.Fatalf("the load failed with %T %v; want diagnostics", err, err)
	}
	const want = "`derive FromJson for Percent`: `Percent` is a validated type, and a value read from JSON may not satisfy its rule " +
		"`fn n -> n >= 0 and n <= 100`; write `impl FromJson for Percent` by hand, and build the value with `Percent.option_from(...)`"
	if len(ds) != 1 || ds[0].Line != 7 || ds[0].Message != want {
		t.Errorf("diagnostics = %v, want one at line 7 reading %q", ds, want)
	}
}
