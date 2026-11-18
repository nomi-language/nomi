package analysis

import (
	"os"
	"path/filepath"
	"testing"
)

// A table or key nomi.toml does not have is an error at its line, with the
// nearest known name when one is close.
func TestManifest_UnknownKeysAreErrors(t *testing.T) {
	cases := []struct{ name, toml, want string }{
		{"a misspelled key", "[module]\nname = \"app\"\nnme = 1\n",
			"m.toml:3: [module] has no key `nme`; did you mean `name`?"},
		{"a misspelled table", "[module]\nname = \"app\"\n\n[i18m]\nlocales = [\"en\"]\n",
			"m.toml:4: nomi.toml has no [i18m] table; did you mean [i18n]?"},
		{"a table far from every other", "[module]\nname = \"app\"\n[bogus]\nx = 1\n",
			"m.toml:3: nomi.toml has no [bogus] table; its tables are [i18n], [module], [money]"},
		{"a key outside every table", "top = 1\n[module]\nname = \"app\"\n",
			"m.toml:1: nomi.toml has no top-level key `top`; every key is in a table ([i18n], [module], [money])"},
		{"a key far from every other", "[module]\nname = \"app\"\nwhatever = true\n",
			"m.toml:3: [module] has no key `whatever`; its keys are `name`, `entry_points`"},
		{"a dotted key", "[module]\nname = \"app\"\ni18n.localez = [\"en\"]\n",
			"m.toml:3: [module] has no key `i18n`; its keys are `name`, `entry_points`"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			m, err := ParseManifestData([]byte(c.toml), "m.toml")
			if err == nil {
				t.Fatalf("the manifest is accepted (%+v); want %q", m, c.want)
			}
			if err.Error() != c.want {
				t.Errorf("error:\n%s\nwant:\n%s", err, c.want)
			}
		})
	}
}

// A top-level table named for the module itself or a module it requires
// belongs to that module's tools, which read it; any other is an error.
func TestManifest_ARequiredModulesTableIsItsTools(t *testing.T) {
	root := t.TempDir()
	app := filepath.Join(root, "app")
	kit := filepath.Join(root, "kit")
	for path, text := range map[string]string{
		filepath.Join(app, "go.mod"):    "module example.com/app\n\ngo 1.27.0\n\nrequire example.com/kit v0.0.0\n\nreplace example.com/kit => ../kit\n",
		filepath.Join(app, "nomi.toml"): "[module]\nname = \"app\"\n\n[kit.database.main]\ndialect = \"sqlite\"\n\n[app]\nanything = 1\n",
		filepath.Join(kit, "go.mod"):    "module example.com/kit\n\ngo 1.27.0\n",
		filepath.Join(kit, "nomi.toml"): "[module]\nname = \"kit\"\n",
	} {
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	if _, err := LoadManifest(app); err != nil {
		t.Fatalf("a required module's table is refused: %v", err)
	}
	writeManifestFile(t, app, "nomi.toml", "[module]\nname = \"app\"\n\n[kitt.database.main]\ndialect = \"sqlite\"\n")
	_, err := LoadManifest(app)
	want := filepath.Join(app, "nomi.toml") + ":4: nomi.toml has no [kitt] table; its tables are [i18n], [module], [money]"
	if err == nil || err.Error() != want {
		t.Errorf("error: %v\nwant: %s", err, want)
	}
}
