package doctest

import (
	"fmt"
	"reflect"
	"slices"
	"strings"
	"testing"
)

func TestInfoWords(t *testing.T) {
	md := "```nomi-run error\nx\n```\n\n```nomi-run no-run\ny\n```\n\n```nomi-run\nz\n```\n\n```nomi-run ignore\nw\n```\n" +
		"\n```nomi-run manual\nv\n```\n\n```nomi-run manual error\nu\n```\n\n```nomi-run manual expand\nt\n```\n" +
		"\n```nomi-run predict\ns\n```\n\n```nomi-run frame lesson\nr\n```\n"
	blocks := ExtractBlocks(md, "nomi-run")
	if len(blocks) != 9 {
		t.Fatalf("expected nine blocks, got %d", len(blocks))
	}
	for i, want := range []bool{false, false, true, true, true, false, true, true, true} {
		if got := blocks[i].Runs(); got != want {
			t.Errorf("block %d (%v): Runs() = %v, want %v", i, blocks[i].Info, got, want)
		}
	}
	// `expand` is no word a block carries.
	for i, want := range [][]string{nil, nil, nil, {"ignore"}, nil, nil, {"expand"}, nil, nil} {
		if got := blocks[i].UnknownInfo(); !reflect.DeepEqual(got, want) {
			t.Errorf("block %d: UnknownInfo() = %#v, want %#v", i, got, want)
		}
	}
}

func TestFences(t *testing.T) {
	md := "a\n```\nplain\n```\n\n```tree\nx/\n```\n\n```nomi-run error\ny\n```\n"
	var got []string
	for _, b := range Fences(md) {
		got = append(got, fmt.Sprintf("%s@%d:%s", b.Lang, b.Line, b.Code))
	}
	if want := []string{"@2:plain", "tree@6:x/", "nomi-run@10:y"}; !reflect.DeepEqual(got, want) {
		t.Errorf("Fences = %q, want %q", got, want)
	}
	if blocks := ExtractBlocks(md, "tree"); len(blocks) != 1 || blocks[0].Line != 6 {
		t.Errorf("ExtractBlocks(tree) = %+v, want the one tree block at line 6", blocks)
	}
}

// A marker belongs to the fence above it, and one before every fence to
// none.
func TestMarkedFences(t *testing.T) {
	md := "<!-- edit here -->\n\n```nomi-run build\nx\n```\n<!-- expect\n1\n-->\n\ntext\n\n<!-- edit here -->\n\n```text\ny\n```\n\n  <!-- edit here -->\n"
	blocks, before := MarkedFences(md)
	if !reflect.DeepEqual(before, []int{1}) {
		t.Errorf("before = %v, want [1]", before)
	}
	if len(blocks) != 2 || !reflect.DeepEqual(blocks[0].EditHere, []Marker{{Line: 12}}) || !reflect.DeepEqual(blocks[1].EditHere, []Marker{{Line: 18}}) {
		t.Errorf("blocks = %+v, want the build block with the marker at 12 and the text block with the one at 18", blocks)
	}
}

// A ```nomi-step fence is its marker's when only blank lines come between
// them, and no marker's after anything else.
func TestMarkedFences_AStepFenceFollowsItsMarker(t *testing.T) {
	md := "```nomi-run build\nx\n```\n\n<!-- edit here -->\n\n\n```nomi-step\ny\n```\n\n<!-- edit here -->\ntext\n```nomi-step\nz\n```\n<!-- edit here -->\n```text\nw\n```\n"
	blocks, _ := MarkedFences(md)
	if len(blocks) != 4 {
		t.Fatalf("%d blocks, want 4: %+v", len(blocks), blocks)
	}
	markers := blocks[0].EditHere
	if len(markers) != 1 || markers[0].Line != 5 || markers[0].Step == nil {
		t.Fatalf("the build block's markers = %+v, want the one at 5 with its step", markers)
	}
	if s := markers[0].Step; s.Lang != StepLang || s.Line != 8 || s.Code != "y" {
		t.Errorf("the marker at 5 has the step %+v, want the ```nomi-step at 8 holding y", *s)
	}
	if m := blocks[1].EditHere; len(m) != 1 || m[0].Line != 12 || m[0].Step != nil {
		t.Errorf("the step's markers = %+v, want the one at 12, which text keeps from the step after it", m)
	}
	if m := blocks[2].EditHere; len(m) != 1 || m[0].Line != 17 || m[0].Step != nil {
		t.Errorf("the second step's markers = %+v, want the one at 17, whose fence is no step", m)
	}
}

func TestDocCommentMarkdown(t *testing.T) {
	src := "//# Module.\n//# ```text\n//# a\n//# ```\nfn f() -> Int\n    /// ```nomi\n    ///x = 1\n    /// ```\n    1\nend\n"
	want := "Module.\n```text\na\n```\n\n```nomi\nx = 1\n```\n\n\n"
	if got := DocCommentMarkdown(src); got != want {
		t.Errorf("DocCommentMarkdown = %q, want %q", got, want)
	}
	if blocks := Fences(DocCommentMarkdown(src)); len(blocks) != 2 || blocks[1].Lang != "nomi" || blocks[1].Line != 6 {
		t.Errorf("Fences of the doc comments = %+v, want ```text at 2 and ```nomi at 6", blocks)
	}
}

func TestReadOnlyInfo(t *testing.T) {
	blocks := ExtractBlocks("```nomi-run read-only:photos/* manual read-only:notes/a.md read-only:\nx\n```\n", "nomi-run")
	if len(blocks) != 1 {
		t.Fatalf("expected one block, got %d", len(blocks))
	}
	b := blocks[0]
	if got, want := b.UnknownInfo(), []string{"read-only:"}; !reflect.DeepEqual(got, want) {
		t.Errorf("UnknownInfo() = %#v, want %#v: a read-only: word needs a glob", got, want)
	}
	if got, want := b.ReadOnlyGlobs(), []string{"photos/*", "notes/a.md"}; !reflect.DeepEqual(got, want) {
		t.Errorf("ReadOnlyGlobs() = %#v, want %#v", got, want)
	}
	for name, want := range map[string]bool{"photos/beach.jpg": true, "photos/2026/x.jpg": false, "notes/a.md": true, "notes/b.md": false} {
		if got := b.MarkedReadOnly(name); got != want {
			t.Errorf("MarkedReadOnly(%q) = %v, want %v", name, got, want)
		}
	}
}

func TestShownPutsTheFailureOnTheLineAfterTheOutput(t *testing.T) {
	for _, tc := range []struct{ output, failure, want string }{
		{"a\nb\n", "", "a\nb\n"},
		{"a\n", "error: div by zero", "a\nerror: div by zero"},
		{"a", "error: div by zero", "a\nerror: div by zero"},
		{"", "todo reached at main.nomi:6: parse", "todo reached at main.nomi:6: parse"},
	} {
		if got := Shown(tc.output, tc.failure); got != tc.want {
			t.Errorf("Shown(%q, %q) = %q, want %q", tc.output, tc.failure, got, tc.want)
		}
	}
}

// SplitFrame reads back what WithFrame writes: the output, the first
// frame, a later frame when there is one, the sounds the program started
// when it started any, and whether the program reads its input, whose line
// no frame holds.
func TestSplitFrameReadsWhatWithFrameWrites(t *testing.T) {
	const first, later = "Stage{width: 4, height: 3}\nSave\n", "Stage{width: 4, height: 3}\nRestore\n"
	const sounds = "tick 0: Playing{began: 0, voices: []}\ntick 10: Playing{began: 10, voices: []}\n"
	wantSounds := []string{"tick 0: Playing{began: 0, voices: []}", "tick 10: Playing{began: 10, voices: []}"}
	for _, c := range []struct {
		name, shown, first, later, sounds string
		readsInput                        bool
		wantLater, wantSounds             []string
	}{
		{"a still picture", "hi", first, "", "", false, nil, nil},
		{"a moving picture", "", first, later, "", false, []string{"Stage{width: 4, height: 3}", "Restore"}, nil},
		{"a still picture that reads its input", "hi", first, "", "", true, nil, nil},
		{"a game", "", first, later, "", true, []string{"Stage{width: 4, height: 3}", "Restore"}, nil},
		{"a still picture that sounds", "hi", first, "", sounds, false, nil, wantSounds},
		{"a game that sounds", "", first, later, sounds, true, []string{"Stage{width: 4, height: 3}", "Restore"}, wantSounds},
	} {
		text := strings.TrimRight(WithFrame(c.shown, c.first, c.later, c.sounds, c.readsInput), "\n")
		if got := strings.HasSuffix(text, "\n"+InputHeading); got != c.readsInput {
			t.Errorf("%s: the section ends in %q: %v, want %v:\n%s", c.name, InputHeading, got, c.readsInput, text)
		}
		if got := slices.Contains(strings.Split(text, "\n"), SoundsHeading); got != (c.sounds != "") {
			t.Errorf("%s: the section holds %q: %v, want %v:\n%s", c.name, SoundsHeading, got, c.sounds != "", text)
		}
		shown, gotFirst, gotLater, gotSounds, draws, readsInput := SplitFrame(strings.Split(text, "\n"))
		if !draws || readsInput != c.readsInput || strings.Join(shown, "\n") != c.shown || strings.Join(gotFirst, "\n")+"\n" != c.first || !reflect.DeepEqual(gotLater, c.wantLater) || !reflect.DeepEqual(gotSounds, c.wantSounds) {
			t.Errorf("%s: SplitFrame of\n%s\nanswers %q, %q, %q, %q, %v, %v", c.name, text, shown, gotFirst, gotLater, gotSounds, draws, readsInput)
		}
	}
	if shown, first, later, sounds, draws, readsInput := SplitFrame([]string{"hi"}); draws || readsInput || first != nil || later != nil || sounds != nil || len(shown) != 1 {
		t.Errorf("a block that draws nothing: %q, %q, %q, %q, %v, %v", shown, first, later, sounds, draws, readsInput)
	}
}

func TestExtractBlocksReadsHiddenExpect(t *testing.T) {
	md := `Before.

` + "```nomi" + `
fn main()
  io.print("hi")
end
` + "```" + `
<!-- expect
hi
there
-->

After.`

	blocks := ExtractBlocks(md, "nomi")
	if len(blocks) != 1 {
		t.Fatalf("expected one block, got %d", len(blocks))
	}
	want := []string{"hi", "there"}
	if !reflect.DeepEqual(blocks[0].Expected, want) {
		t.Fatalf("expected hidden output %#v, got %#v", want, blocks[0].Expected)
	}
}

func TestToolInfo(t *testing.T) {
	blocks := ExtractBlocks("```nomi-run manual tool:sqlkit/generate tool:sqlkit tool:/x\nx\n```\n", "nomi-run")
	if len(blocks) != 1 {
		t.Fatalf("expected one block, got %d", len(blocks))
	}
	b := blocks[0]
	if got, want := b.UnknownInfo(), []string{"tool:sqlkit", "tool:/x"}; !reflect.DeepEqual(got, want) {
		t.Errorf("UnknownInfo() = %#v, want %#v: a tool: word names a module and a tool", got, want)
	}
	if got, want := b.Tools(), []Tool{{Module: "sqlkit", Name: "generate"}}; !reflect.DeepEqual(got, want) {
		t.Errorf("Tools() = %#v, want %#v", got, want)
	}
}
