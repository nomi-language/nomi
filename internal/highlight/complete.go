package highlight

import (
	"context"
	"maps"
	"path/filepath"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/completion"
	"github.com/nomi-language/nomi/internal/fileuri"
	"github.com/nomi-language/nomi/internal/hoverdoc"
	"github.com/nomi-language/nomi/internal/textpos"
	"github.com/nomi-language/nomi/internal/tourpackages"
	"github.com/nomi-language/nomi/internal/virtualproject"
	"github.com/nomi-language/nomi/std"
)

// MaxCompletions is how many items a tour editor's completion answers.
const MaxCompletions = 50

// Completions is the answer to a tour editor's completion request
// (cmd/nomi-wasm's nomiCompleteIn): the items, best first, and whether
// there were more than MaxCompletions.
type Completions struct {
	Items []Completion `json:"items"`
	Cut   bool         `json:"cut"`
}

// Completion is one item of Completions. From and To are 0-based offsets
// into the cursor's line, in UTF-16 code units as the page counts them: the
// text between them, the part of the word already typed and the rest of
// the identifier after the cursor, is what Insert replaces. Doc is the
// first paragraph of the item's documentation, in the Markdown hover
// writes.
type Completion struct {
	Label  string `json:"label"`
	Kind   string `json:"kind"`
	Detail string `json:"detail"`
	Doc    string `json:"doc,omitempty"`
	Insert string `json:"insert"`
	From   int    `json:"from"`
	To     int    `json:"to"`
}

// Completer answers completion in the tabs of a tour block as the language
// server answers it in an editor's documents (internal/completion), from a
// document manager of its own that holds the block's tabs as open
// documents. The block is written under dir as the files of a project, so
// the manager reads its nomi.toml and the packages the tour links as the
// server reads a project on disk. A text that does not parse is analyzed
// as the server analyzes one (analysis.DocumentManager parses
// resiliently), so a request mid-edit from a cold start answers as the
// server would.
type Completer struct {
	dir string
	dm  *analysis.DocumentManager
	// layout is the files last written under dir, each Nomi file's text
	// left out, since the manager reads a tab's text from its document;
	// root is the directory they are in.
	layout map[string]string
	root   string
	// open are the tabs open in dm, by URI.
	open map[string]bool
}

// NewCompleter makes a Completer that writes blocks under dir, a directory
// only it writes.
func NewCompleter(dir string) *Completer {
	dm := analysis.NewDocumentManager()
	dm.SetStdlibSource("", std.ReadFile)
	return &Completer{dir: dir, dm: dm, open: map[string]bool{}}
}

// CompleteIn answers the completions at (line, col) of the tab name names
// (`main.nomi`) in marked, a block's source with its `// FILE:` markers and
// the packages the tour links attached (tourpackages.Source); line is
// 1-based and col is 1-based in UTF-16 code units, as HoverIn counts them.
// A source with no markers is one tab, `main.nomi`.
func (c *Completer) CompleteIn(marked, name string, line, col int) (out Completions) {
	out.Items = []Completion{}
	defer func() {
		if recover() != nil {
			out = Completions{Items: []Completion{}}
		}
	}()
	uri, text, ok := c.load(marked, name)
	if !ok {
		return out
	}
	// The stdlib as far as it is built: an analysis extends it with the
	// modules the block reaches.
	lib := std.Shared()
	c.dm.SetStdlib(lib.Primitives, lib.Modules, lib.Files)
	c.dm.AnalyzeLatest(context.Background(), uri)
	lib = lib.Latest()
	starts := textpos.LineStarts(text)
	pos := analysis.Pos{Line: line, Col: ByteCol(text, line, col)}
	res := completion.Complete(completion.Env{Docs: c.dm, Std: lib}, c.dm.Snapshot(uri), starts, pos, "")
	if res == nil {
		return out
	}
	for i := range res.Items {
		it := &res.Items[i]
		if it.Import != nil {
			// Accepting it adds an import, which the page does not write.
			continue
		}
		if len(out.Items) == MaxCompletions {
			out.Cut = true
			break
		}
		out.Items = append(out.Items, Completion{
			Label:  it.Label,
			Kind:   it.Kind.Word(),
			Detail: it.Detail,
			Doc:    hoverdoc.FirstParagraph(it.Doc()),
			Insert: it.Text,
			From:   lineOffset(text, starts, it.Start),
			To:     lineOffset(text, starts, it.End),
		})
	}
	return out
}

// load writes marked's files under dir when they are not the files last
// written there, opens its Nomi tabs in the manager with the text each
// holds, closing a tab of another block, and answers the URI and text of
// the tab name names. A Nomi file of a package the tour links is no tab,
// and is read from its file as a dependency's is.
func (c *Completer) load(marked, name string) (uri, text string, ok bool) {
	if !strings.Contains(marked, "// FILE:") {
		marked = "// FILE: " + SingleFile + "\n" + marked
	}
	project, err := virtualproject.FromMarkedSourceAsPackages(marked)
	if err != nil {
		return "", "", false
	}
	layout := map[string]string{}
	for path, src := range project.Files {
		if !isTab(path) {
			layout[path] = src
		} else {
			layout[path] = ""
		}
	}
	if !maps.Equal(layout, c.layout) {
		root, err := project.Write(c.dir)
		if err != nil {
			return "", "", false
		}
		c.layout, c.root = layout, root
	}
	tabs := map[string]bool{}
	for path, src := range project.Files {
		if !isTab(path) {
			continue
		}
		u := fileuri.FromPath(filepath.Join(c.root, filepath.FromSlash(path)))
		tabs[u] = true
		if snap := c.dm.Snapshot(u); snap == nil || snap.Text != src {
			c.dm.SetText(u, src)
		}
	}
	for u := range c.open {
		if !tabs[u] {
			c.dm.Close(u)
		}
	}
	c.open = tabs
	uri = fileuri.FromPath(filepath.Join(c.root, filepath.FromSlash(virtualproject.NormalizeModuleName(name)+".nomi")))
	if !tabs[uri] {
		return "", "", false
	}
	return uri, c.dm.Snapshot(uri).Text, true
}

// isTab reports whether path, a file of a block with its linked packages
// attached, is one of the block's own Nomi tabs.
func isTab(path string) bool {
	return strings.HasSuffix(path, ".nomi") && !strings.Contains("/"+path, "/"+tourpackages.PackagesDir+"/")
}

// lineOffset is the 0-based UTF-16 offset of the byte at off of text into
// its line.
func lineOffset(text string, starts []int, off int) int {
	start := starts[textpos.LineOf(starts, off)]
	return textpos.UTF16Len(text[start:off])
}
