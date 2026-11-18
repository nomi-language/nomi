package reactor

import (
	"testing"
	"time"
)

// The options nomi_load_with and nomi_call_with read: each key the export
// takes, and an error naming what is wrong with anything else.
func TestParseOptions(t *testing.T) {
	ok := []struct {
		data string
		want callOptions
	}{
		{"", callOptions{}},
		{"{}", callOptions{}},
		{`{"allow": []}`, callOptions{held: true, allow: []string{}}},
		{`{"allow": ["std::io", "std::fs"], "timeout_ms": 250}`, callOptions{held: true, allow: []string{"std::io", "std::fs"}, timeout: 250 * time.Millisecond}},
	}
	for _, c := range ok {
		got, err := parseOptions("nomi_load_with", []byte(c.data), keyAllow, keyTimeout)
		if err != nil {
			t.Errorf("%s: %v", c.data, err)
			continue
		}
		if got.held != c.want.held || len(got.allow) != len(c.want.allow) || got.timeout != c.want.timeout {
			t.Errorf("%s: %+v, want %+v", c.data, got, c.want)
		}
	}
	bad := []struct{ data, want string }{
		{`{"allwo": []}`, `nomi_load_with has no option "allwo"; its options are "allow" and "timeout_ms"`},
		{`[]`, `nomi_load_with: the options must be one JSON object, such as {"allow": ["std::io"], "timeout_ms": 500}`},
		{`{} {}`, `nomi_load_with: the options must be one JSON object, such as {"allow": ["std::io"], "timeout_ms": 500}`},
		{`{"allow": null}`, `nomi_load_with: "allow" must be an array of names, such as ["std::io"]; [] allows nothing`},
		{`{"allow": [1]}`, `nomi_load_with: "allow" must be an array of names, such as ["std::io"]; [] allows nothing`},
		{`{"timeout_ms": 0}`, `nomi_load_with: "timeout_ms" must be a whole number of milliseconds above 0, such as 500, not 0`},
		{`{"timeout_ms": 1.5}`, `nomi_load_with: "timeout_ms" must be a whole number of milliseconds above 0, such as 500, not 1.5`},
		{`{"timeout_ms": "500"}`, `nomi_load_with: "timeout_ms" must be a whole number of milliseconds above 0, such as 500, not "500"`},
	}
	for _, c := range bad {
		_, err := parseOptions("nomi_load_with", []byte(c.data), keyAllow, keyTimeout)
		if err == nil || err.Error() != c.want {
			t.Errorf("%s: %v\nwant %s", c.data, err, c.want)
		}
	}
	if _, err := parseOptions("nomi_call_with", []byte(`{"allow": []}`), keyTimeout); err == nil ||
		err.Error() != `nomi_call_with has no option "allow"; its options are "timeout_ms"` {
		t.Errorf("a call's allow: %v", err)
	}
}
