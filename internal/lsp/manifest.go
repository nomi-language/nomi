package lsp

import (
	"sync"
	"time"

	"github.com/nomi-language/nomi/internal/analysis"
)

// manifestDelay is how long an edited nomi.toml waits for the next edit
// before the open documents are checked against it again.
const manifestDelay = 300 * time.Millisecond

// manifestEdits holds each edited nomi.toml's debounced recheck.
type manifestEdits struct {
	mu     sync.Mutex
	timers map[string]*time.Timer
}

// setManifest makes text the open nomi.toml at uri's content, and
// rechecks what reads it once the edits pause.
func (s *Server) setManifest(uri, text string) {
	analysis.SetEditedManifest(uriToPath(uri), text)
	e := &s.manifestEdits
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.timers == nil {
		e.timers = map[string]*time.Timer{}
	}
	if t := e.timers[uri]; t != nil {
		t.Stop()
	}
	e.timers[uri] = time.AfterFunc(manifestDelay, func() { s.manifestChanged(uri) })
}

// closeManifest returns a closed nomi.toml to the disk's text and rechecks
// what reads it.
func (s *Server) closeManifest(uri string) {
	analysis.ClearEditedManifest(uriToPath(uri))
	e := &s.manifestEdits
	e.mu.Lock()
	if t := e.timers[uri]; t != nil {
		t.Stop()
		delete(e.timers, uri)
	}
	e.mu.Unlock()
	s.manifestChanged(uri)
}
