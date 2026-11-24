package main

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// A workspace's commands: `nomi fetch` in a member's subdirectory fetches
// for every member and writes the one nomi.lock at the workspace's root,
// `nomi run` in a member takes the workspace's version of a package it
// names at a lower one, and `nomi add` at the root, which is no package,
// is an error that names the members.
func TestPackages_AWorkspaceSharesOneLock(t *testing.T) {
	c := newModuleCLI(t)
	for _, v := range []string{"v1.0.0", "v1.1.0"} {
		c.host.Tag("example.com/kit", v, map[string]string{
			"nomi.toml": "[package]\nname = \"kit\"\n",
			"kit.nomi":  "pub fn version() -> String\n    \"" + v + "\"\nend\n",
		})
	}
	root := filepath.Join(t.TempDir(), "ws")
	mustWrite(t, filepath.Join(root, "nomi-workspace.toml"), "members = [\"billing\", \"shop\"]\n")
	for name, v := range map[string]string{"billing": "v1.0.0", "shop": "v1.1.0"} {
		mustWrite(t, filepath.Join(root, name, "nomi.toml"), "[package]\nname = \""+name+"\"\nentry_points = [\"main\"]\n\n[dependencies]\n"+
			"kit = { repo = \"example.com/kit\", version = \""+v+"\" }\n")
		mustWrite(t, filepath.Join(root, name, "main.nomi"), "import\n    std::io\n    kit\nend\n\nfn main()\n    io.print(kit.version())\nend\n")
	}
	sub := filepath.Join(root, "billing", "docs")
	if err := os.MkdirAll(sub, 0o755); err != nil {
		t.Fatal(err)
	}

	real, err := filepath.EvalSymlinks(root)
	if err != nil {
		t.Fatal(err)
	}
	if out := c.must(sub, "fetch"); out != "1 package in the package cache for "+real {
		t.Errorf("nomi fetch in a member printed %q", out)
	}
	if lock := mustRead(t, filepath.Join(root, "nomi.lock")); !strings.Contains(lock, "example.com/kit . v1.1.0 ") {
		t.Errorf("the workspace's nomi.lock:\n%s", lock)
	}
	if _, err := os.Stat(filepath.Join(root, "billing", "nomi.lock")); err == nil {
		t.Error("nomi fetch wrote a nomi.lock in the member")
	}
	if out := c.must(filepath.Join(root, "billing"), "run", "main.nomi"); out != "v1.1.0" {
		t.Errorf("nomi run in billing printed %q, want the workspace's v1.1.0", out)
	}

	var stderr string
	_, stderr, err = c.run(root, "add", "example.com/kit")
	want := "nomi add: . is a workspace's root, which is not a package; run nomi add in the member whose nomi.toml it changes: billing and shop"
	if err == nil || stderr != want {
		t.Errorf("nomi add at the workspace's root: %v\n%s\nwant %s", err, stderr, want)
	}
}

// `nomi tool` in a member runs the tool in the member's own project: the
// member's names, the dependency its nomi.toml names by a directory, and
// the dependency's tool, as outside a workspace.
func TestToolCommand_InAWorkspaceMember(t *testing.T) {
	root := filepath.Join(t.TempDir(), "ws")
	if err := os.CopyFS(root, os.DirFS(toolFixture)); err != nil {
		t.Fatal(err)
	}
	mustWrite(t, filepath.Join(root, "nomi-workspace.toml"), "members = [\"rates\", \"csvdata\"]\n")
	rates := filepath.Join(root, "rates")
	out, err := runNomiInDir(t, t.TempDir(), rates, "", "tool", "csvdata", "rows", "data/rates.csv", "data/names.csv")
	if want := "data/rates.csv: 3 rows\ndata/names.csv: 3 rows\n"; err != nil || out != want {
		t.Errorf("nomi tool in a member: %v\n%s\nwant:\n%s", err, out, want)
	}
	out, err = runNomiInDir(t, t.TempDir(), rates, "", "tool", "csvdata", "generate", "--check")
	if err != nil || out != "up to date\n" {
		t.Errorf("nomi tool csvdata generate --check in a member: %v\n%s", err, out)
	}
}
