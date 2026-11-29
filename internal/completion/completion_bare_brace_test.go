package completion

import "testing"

func TestBraceMayOpenLiteral(t *testing.T) {
	tests := []struct {
		text string
		want bool
	}{
		{"Point{", true},
		{"a: Address = {", true},
		{"Person{address: {", true},
		{"greet({", true},
		{"[{", true},
		{".Circle{", true},
		{"0 -> {", true},
		{"return {", true},
		{"x\n    {", true},
		{"xs |> then fn x -> {", true},
		{"{", true},
		{"fn f() {", false},
		{"fn f() -> Address {", false},
		{"if c {", false},
		{"else {", false},
		{"case n {", false},
	}
	for _, tt := range tests {
		if got := braceMayOpenLiteral(tt.text, len(tt.text)-1); got != tt.want {
			t.Errorf("braceMayOpenLiteral(%q) = %v, want %v", tt.text, got, tt.want)
		}
	}
}

