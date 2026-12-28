package rustengine

import (
	"bufio"
	"encoding/json"
	"errors"
	"io"
	"os"
	"os/exec"
	"sync"
	"time"
)

// Debugging is a program under the engine's debugger, in a process of its own.
// Requests go to it and events come from it as rust/nomi-vm's crate
// documentation says ("The debugger's protocol"). Its methods may be called
// from any goroutine.
type Debugging struct {
	// Stdin is the program's standard input. Stdout and Stderr have what the
	// program writes, and an Event says when and how much.
	Stdin          io.WriteCloser
	Stdout, Stderr io.ReadCloser

	cmd      *exec.Cmd
	closed   sync.Once
	events   *os.File
	wmu      sync.Mutex
	requests *os.File

	mu      sync.Mutex
	came    *sync.Cond
	asked   int
	answers map[int]chan message
	queue   []Event
	// over says that nothing more comes from the engine.
	over bool
}

// Event is something the program or its engine did. Kind says which of the
// fields it has.
type Event struct {
	Kind string `json:"event"`

	// Of `stopped`, and Pos of `arrived` too.
	Reason    string `json:"reason"`
	Text      string `json:"text"`
	Thread    int    `json:"thread"`
	Pos       *Pos   `json:"pos"`
	AtLine    bool   `json:"at_line"`
	Functions []int  `json:"functions"`

	// Of `arrived`.
	Breakpoint int    `json:"breakpoint"`
	Run        uint64 `json:"run"`
	Replays    bool   `json:"replays"`

	// Of `wrote`.
	To    string `json:"to"`
	Bytes int64  `json:"bytes"`

	// Of `ended`.
	Status int     `json:"status"`
	Error  *string `json:"error"`
}

// Pos is a place in the program's source.
type Pos struct {
	File    string `json:"file"`
	Line    int    `json:"line"`
	Col     int    `json:"col"`
	EndLine int    `json:"end_line"`
	EndCol  int    `json:"end_col"`
}

// message is a line from the engine: an answer, whose ID is not 0, or an
// event. Error is of either.
type message struct {
	ID int             `json:"id"`
	OK json.RawMessage `json:"ok"`
	Event
}

// errOver is the answer to a request that the engine ended before.
var errOver = errors.New("the program has ended")

func debugging(cmd *exec.Cmd, requests, events *os.File) (*Debugging, error) {
	d := &Debugging{cmd: cmd, requests: requests, events: events, answers: map[int]chan message{}}
	d.came = sync.NewCond(&d.mu)
	var err error
	if d.Stdin, err = cmd.StdinPipe(); err == nil {
		if d.Stdout, err = cmd.StdoutPipe(); err == nil {
			d.Stderr, err = cmd.StderrPipe()
		}
	}
	if err == nil {
		err = cmd.Start()
	}
	if err != nil {
		requests.Close()
		events.Close()
		return nil, err
	}
	go d.read()
	return d, nil
}

// read takes the engine's lines until it has no more: an answer to who asked,
// an event to the queue.
func (d *Debugging) read() {
	lines := bufio.NewReader(d.events)
	for {
		line, err := lines.ReadBytes('\n')
		var m message
		if err == nil {
			err = json.Unmarshal(line, &m)
		}
		d.mu.Lock()
		switch {
		case err != nil:
			d.over = true
			for id, asked := range d.answers {
				close(asked)
				delete(d.answers, id)
			}
		case m.ID != 0:
			if asked := d.answers[m.ID]; asked != nil {
				asked <- m
				delete(d.answers, m.ID)
			}
		default:
			d.queue = append(d.queue, m.Event)
		}
		d.came.Broadcast()
		d.mu.Unlock()
		if err != nil {
			return
		}
	}
}

// Next is the engine's next event, in order, which it waits for. False when
// there is none after an engine that ended or was killed.
func (d *Debugging) Next() (Event, bool) {
	d.mu.Lock()
	defer d.mu.Unlock()
	for len(d.queue) == 0 && !d.over {
		d.came.Wait()
	}
	if len(d.queue) == 0 {
		return Event{}, false
	}
	ev := d.queue[0]
	d.queue = d.queue[1:]
	return ev, true
}

// Ask sends the request that do names, with these members, and reads its
// answer into answer, which may be nil. The error is the engine's when it
// refuses.
func (d *Debugging) Ask(do string, with map[string]any, answer any) error {
	asked := make(chan message, 1)
	d.mu.Lock()
	if d.over {
		d.mu.Unlock()
		return errOver
	}
	d.asked++
	id := d.asked
	d.answers[id] = asked
	d.mu.Unlock()
	request := map[string]any{"id": id}
	for name, value := range with {
		request[name] = value
	}
	d.Tell(do, request)
	m, ok := <-asked
	switch {
	case !ok:
		return errOver
	case m.Error != nil:
		return errors.New(*m.Error)
	case answer == nil:
		return nil
	}
	return json.Unmarshal(m.OK, answer)
}

// Tell sends a request that has no answer. One to an engine that ended is
// lost.
func (d *Debugging) Tell(do string, with map[string]any) {
	request := map[string]any{"do": do}
	for name, value := range with {
		request[name] = value
	}
	line, err := json.Marshal(request)
	if err != nil {
		// Requests hold strings, numbers and lists of them.
		panic(err)
	}
	d.wmu.Lock()
	defer d.wmu.Unlock()
	_, _ = d.requests.Write(append(line, '\n'))
}

// Kill ends the program where it stands, and waits for the process.
func (d *Debugging) Kill() {
	_ = d.cmd.Process.Kill()
	// A program that this one started may hold the other ends open.
	for _, end := range []io.Closer{d.events, d.Stdout, d.Stderr} {
		_ = end.Close()
	}
	d.Close()
}

// Left is what the engine wrote to its standard error and announced by no
// event, as it does when it breaks down.
func (d *Debugging) Left() string {
	if pipe, ok := d.Stderr.(*os.File); ok {
		_ = pipe.SetReadDeadline(time.Now().Add(time.Second))
	}
	left, _ := io.ReadAll(d.Stderr)
	return string(left)
}

// Close waits for the process, once nothing more is read from it.
func (d *Debugging) Close() {
	d.closed.Do(func() {
		d.wmu.Lock()
		_ = d.requests.Close()
		d.wmu.Unlock()
		_ = d.cmd.Wait()
		_ = d.events.Close()
	})
}
