package rt

// The values std/http reaches outside the machine, as slots rt carries and
// never opens, as processes.go does for std/process: internal/stdhttp holds
// Go's client and the responses it answers. `http_testing.run` installs a
// fake for the dynamic extent of one call (EnterNetwork): the function that
// answers each request in place of the network, and the requests it
// answered. Tasks spawned inside inherit it with the rest of the frame.

// HTTPClient is std/http_host's `Client`: a client internal/stdhttp made.
type HTTPClient struct{ v any }

// NewHTTPClient wraps v as a value.
func NewHTTPClient(v any) HTTPClient { return HTTPClient{v: v} }

// Value is what the value wraps.
func (c HTTPClient) Value() any { return c.v }

// HTTPExchange is std/http_host's `Exchange`: a response a client answered.
type HTTPExchange struct{ v any }

// NewHTTPExchange wraps v as a value.
func NewHTTPExchange(v any) HTTPExchange { return HTTPExchange{v: v} }

// Value is what the value wraps.
func (e HTTPExchange) Value() any { return e.v }

// NetworkFake is what `http_testing.run` installs: the Nomi function that
// answers each request, and the requests it answered, in order.
type NetworkFake struct {
	Answer   any
	Answered *[]any
}

// EnterNetwork returns the frame a call runs on with fake answering its
// std/http requests: a child of parent that carries it, as every frame and
// task derived from it does.
func EnterNetwork(parent *Frame, fake NetworkFake) *Frame {
	child := *parent
	child.network = &fake
	return &child
}

// NetworkOf is the fake the frame's std/http requests reach (the innermost
// EnterNetwork), or nil for the network.
func NetworkOf(fr *Frame) *NetworkFake {
	if fr == nil {
		return nil
	}
	f, _ := fr.network.(*NetworkFake)
	return f
}
