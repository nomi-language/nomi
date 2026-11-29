package completion

import "testing"

func TestSnakeCase(t *testing.T) {
	for typeName, want := range map[string]string{
		"Game": "game", "UserId": "user_id", "HTTPClient": "http_client", "Utf8Text": "utf8_text", "IO": "io",
	} {
		if got := snakeCase(typeName); got != want {
			t.Errorf("snakeCase(%q) = %q, want %q", typeName, got, want)
		}
	}
}


