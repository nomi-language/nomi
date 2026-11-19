package analysis

import (
	"strings"
	"testing"
)

// writeTestModule is the [module] table the tables are written after.
const writeTestModule = "[module]\nname = \"app\"\nentry_points = [\"main\"]\n"

// WriteCapabilityTables keeps each comment that belongs to a key it
// keeps, and drops one that belongs to a key it removes: a comment line
// directly above a key, one on its line, and in a list written one name
// per line, one above or on a name's line. A comment no key owns stays,
// and so does a run of blank lines, unless removing a key leaves two runs
// together. A key the table lacks is added after the keys it has, with no
// comment.
func TestWriteCapabilityTables_RulesForComments(t *testing.T) {
	app := t.TempDir()
	tight := func() *Capabilities {
		return &Capabilities{
			Std: []string{"std::fs", "std::io"}, StdInTests: []string{"std::instant"},
			Modules: map[string][]string{"example.com/app": {"std::io"}, "example.com/pricing": {"std::fs"}, "example.com/pure": {}},
		}
	}
	withoutPure := tight()
	delete(withoutPure.Modules, "example.com/pure")
	withProcess := tight()
	withProcess.Std = []string{"std::fs", "std::io", "std::process"}
	// caps and mods are the two tables as tight writes them.
	caps := "[capabilities]\nstd = [\"std::fs\", \"std::io\"]\nstd_in_tests = [\"std::instant\"]\n\n"
	mods := "\n[capabilities.modules]\n\"example.com/app\" = [\"std::io\"]\n\"example.com/pricing\" = [\"std::fs\"]\n\"example.com/pure\" = []\n"
	cases := []struct {
		name, before, after string
		c                   *Capabilities
	}{{
		name: "a list one name per line",
		before: "[capabilities]\nstd = [\n    # through pricing\n    \"std::fs\",\n    \"std::io\",  # printing\n\n    # to remove\n    \"std::net\", # gone\n]\n" +
			"std_in_tests = [\"std::instant\"]  # the clock\n" + mods,
		after: "[capabilities]\nstd = [\n    # through pricing\n    \"std::fs\",\n    \"std::io\",  # printing\n    \"std::process\",\n]\n" +
			"std_in_tests = [\"std::instant\"]  # the clock\n" + mods,
		c: withProcess,
	}, {
		name: "a list that no longer holds a name",
		before: "[capabilities]\nstd = [\"std::fs\", \"std::io\"]\n# the clock\nstd_in_tests = [\"std::instant\"]\n\n# ours\ngo = [\"example.com/app\"]\n" +
			"require_module_lists = false\n" + mods,
		after: "[capabilities]\nstd = [\"std::fs\", \"std::io\"]\n# the clock\nstd_in_tests = [\"std::instant\"]\n\nrequire_module_lists = false\n" + mods,
		c:     tight(),
	}, {
		name:   "a comment on a key's line",
		before: "[capabilities]\nstd = [\"std::io\"]  # what it does\nstd_in_tests = [\"std::instant\", \"std::net\"] # tests\n" + mods,
		after:  "[capabilities]\nstd = [\"std::io\", \"std::fs\"]  # what it does\nstd_in_tests = [\"std::instant\"] # tests\n" + mods,
		c:      tight(),
	}, {
		name: "a comment no key owns",
		before: caps + "[capabilities.modules]\n# the project\n\"example.com/app\" = [\"std::io\"]\n\n# Dependencies, by path.\n\n" +
			"# computes\n\"example.com/pricing\" = []\n# reaches nothing\n\"example.com/pure\" = []\n",
		after: caps + "[capabilities.modules]\n# the project\n\"example.com/app\" = [\"std::io\"]\n\n# Dependencies, by path.\n\n" +
			"# computes\n\"example.com/pricing\" = [\"std::fs\"]\n",
		c: withoutPure,
	}, {
		name:   "blank lines a removed key leaves together",
		before: caps + "[capabilities.modules]\n\"example.com/app\" = [\"std::io\"]\n\n\"example.com/pure\" = []\n\n\"example.com/pricing\" = [\"std::fs\"]\n",
		after:  caps + "[capabilities.modules]\n\"example.com/app\" = [\"std::io\"]\n\n\"example.com/pricing\" = [\"std::fs\"]\n",
		c:      withoutPure,
	}, {
		name:   "a key added",
		before: caps + "[capabilities.modules]\n# the project\n\"example.com/app\" = [\"std::io\"]\n\n# computes\n\"example.com/pricing\" = [\"std::fs\"]\n",
		after:  caps + "[capabilities.modules]\n# the project\n\"example.com/app\" = [\"std::io\"]\n\n# computes\n\"example.com/pricing\" = [\"std::fs\"]\n\n\"example.com/pure\" = []\n",
		c:      tight(),
	}, {
		name:   "a list grown past the width",
		before: "[capabilities]\nstd = [\"std::fs\", \"std::io\"] # all of it\n",
		after: "[capabilities]\nstd = [ # all of it\n    \"std::fs\",\n    \"std::io\",\n    \"std::http\",\n    \"std::instant\",\n" +
			"    \"std::process\",\n    \"std::random\",\n]\n",
		c: &Capabilities{Std: []string{"std::fs", "std::http", "std::instant", "std::io", "std::process", "std::random"}},
	}, {
		name:   "CRLF line endings",
		before: "# app\r\n[module]\r\nname = \"app\"\r\n\r\n[capabilities]\r\n# all\r\nstd = [\"std::io\"]\r\n\r\n[capabilities.modules]\r\n\"example.com/pure\" = [] # none\r\n",
		after: "# app\r\n[module]\r\nname = \"app\"\r\n\r\n[capabilities]\r\n# all\r\nstd = [\"std::io\", \"std::fs\"]\r\nstd_in_tests = [\"std::instant\"]\r\n\r\n" +
			"[capabilities.modules]\r\n\"example.com/pure\" = [] # none\r\n\"example.com/app\" = [\"std::io\"]\r\n\"example.com/pricing\" = [\"std::fs\"]\r\n",
		c: tight(),
	}}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			before := c.before
			if !strings.HasPrefix(before, "# app") {
				before = writeTestModule + "\n" + before
			}
			got, _, err := WriteCapabilityTables(app, []byte(before), c.c)
			if err != nil {
				t.Fatal(err)
			}
			want := c.after
			if !strings.HasPrefix(want, "# app") {
				want = writeTestModule + "\n" + want
			}
			if string(got) != want {
				t.Errorf("written:\n%q\nwant:\n%q", got, want)
			}
		})
	}
}
