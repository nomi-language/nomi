package frontend_test

import (
	"regexp"
	"strings"
	"testing"
)

var hiddenAlias = regexp.MustCompile(`[A-Za-z0-9_]\$`)

// A file that names a std type or module without importing it is told
// which import to write: the one module's, or each module's when a few
// export the name, and none for a name std does not export. The name still
// needs its import. The expansion of a file's `message` and `noun`
// declarations imports std/message under a hidden alias (`message$`); no
// diagnostic names that alias, and the parameter whose type named nothing
// gets no second error from the message checks.
func TestAStdNameWithoutItsImportNamesTheImport(t *testing.T) {
	const noun = "noun shoe `.input {$count :integer} .match $count one {{shoe}} * {{shoes}}`\n\n"
	cases := []struct {
		name, main string
		want       []string
	}{
		{
			"Noun in a message's parameter",
			"import std::io\n\n" + noun +
				"message shoe_count(item: Noun, count: Int) `{$count} {$item :nomi:noun count=$count}`\n\n" +
				"fn main() {\n    io.print(shoe_count(shoe, 3))\n}\n",
			[]string{
				"main.nomi:5:26: unknown type \"Noun\"\n  help: import `std::message.Noun`",
				"main.nomi:8:5: Message does not implement Display (required by `where T: Display`)\n  help: a `Message` is formatted for a reader: `Message.format(m, locale)`",
			},
		},
		{
			"Message.format beside a message",
			"import std::io\nimport std::locale.Locale\nimport std::message.Noun\n\n" + noun +
				"message shoe_count(item: Noun, count: Int) `{$count} {$item :nomi:noun count=$count}`\n\n" +
				"fn main() {\n    io.print(Message.format(shoe_count(shoe, 3), Locale`en`))\n}\n",
			[]string{"main.nomi:10:14: undefined type or variant 'Message'\n  help: import `std::mail.Message`, `std::message.Message` or `std::websocket.Message`"},
		},
		{
			"Message.format in a file with no message",
			"import std::io\nimport std::locale.Locale\n\n" +
				"fn show(m: Message) -> String {\n    Message.format(m, Locale`en`)\n}\n\nfn main() {\n    io.print(\"\")\n}\n",
			[]string{
				"main.nomi:4:12: unknown type \"Message\"\n  help: import `std::mail.Message`, `std::message.Message` or `std::websocket.Message`",
				"main.nomi:5:5: undefined type or variant 'Message'\n  help: import `std::mail.Message`, `std::message.Message` or `std::websocket.Message`",
			},
		},
		{
			"a std type, a std module and a name std does not export",
			"fn main() {\n    m = Method.Post\n    io.print(m)\n    g = Gizmo.Make\n    _ = g\n}\n",
			[]string{
				"main.nomi:2:9: undefined type or variant 'Method'\n  help: import `std::http.Method`",
				"main.nomi:3:5: undefined variable 'io'\n  help: import `std::io`",
				"main.nomi:4:9: undefined type or variant 'Gizmo'",
			},
		},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			ds := checkShop(t, map[string]string{"main.nomi": c.main})
			if len(ds) == 0 {
				t.Fatalf("the file is accepted:\n%s", c.main)
			}
			for _, d := range ds {
				// A hidden alias is a name with a `$` after it (`message$`);
				// a message's own `{$count}` is not one.
				if hiddenAlias.MatchString(d) {
					t.Errorf("a diagnostic names an internal alias: %s", d)
				}
			}
			if got := strings.Join(ds, "\n"); got != strings.Join(c.want, "\n") {
				t.Errorf("got\n%s\nwant\n%s", got, strings.Join(c.want, "\n"))
			}
		})
	}
}
