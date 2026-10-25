package rt

import (
	"context"
	"io"
)

// The standard streams as std/io's `Reader` and `Writer` values, and where a
// write to stdout or stderr goes.
//
// A machine puts its output and error writers on the context its frames are
// built over (WithStreams), so a write from an adapter (`Writer.write`) and a
// write from the VM's own `io.print` reach one serialized writer and keep
// their order. A write goes to the `io.capture` in force first
// (CaptureWrite, CaptureErrorWrite).

// Reader is std/io's `Reader`: a stream bytes are read from. Only standard
// input is one in this phase; a file or a pipe will be another kind of the
// same value. The value names the stream and never changes.
type Reader struct {
	stream stream
}

// Writer is std/io's `Writer`: a stream bytes are written to, standard
// output or standard error.
type Writer struct {
	stream stream
}

type stream uint8

const (
	streamStdin stream = iota + 1
	streamStdout
	streamStderr
)

type streamsKey struct{}

type streams struct{ out, err io.Writer }

// WithStreams answers ctx carrying the program's output and error writers,
// for every frame built over it. Either may be nil: output then goes nowhere
// and errors to the diagnostic output (WithDiagnosticOutput) or os.Stderr.
func WithStreams(ctx context.Context, out, err io.Writer) context.Context {
	return context.WithValue(ctx, streamsKey{}, streams{out: out, err: err})
}

func streamsOf(fr *Frame) streams {
	if fr != nil && fr.ctx != nil {
		if s, ok := fr.ctx.Value(streamsKey{}).(streams); ok {
			return s
		}
	}
	return streams{}
}

// WriteError writes s to the frame's standard error: the `io.capture` in
// force, else the program's error writer. It is `io.eprint` and `io.ewrite`
// once rendered.
func WriteError(fr *Frame, s string) {
	if CaptureErrorWrite(fr, s) {
		return
	}
	w := streamsOf(fr).err
	if w == nil {
		var ctx context.Context
		if fr != nil {
			ctx = fr.ctx
		}
		w = diagnosticOutput(ctx)
	}
	_, _ = io.WriteString(w, s)
}

// writeOutput writes s to the frame's standard output: the `io.capture` in
// force, else the program's output writer.
func writeOutput(fr *Frame, s string) {
	if CaptureWrite(fr, s) {
		return
	}
	if w := streamsOf(fr).out; w != nil {
		_, _ = io.WriteString(w, s)
	}
}

// IOStdin is `io.stdin()`.
func IOStdin() Reader { return Reader{stream: streamStdin} }

// IOStdout is `io.stdout()`.
func IOStdout() Writer { return Writer{stream: streamStdout} }

// IOStderr is `io.stderr()`.
func IOStderr() Writer { return Writer{stream: streamStderr} }

// ReaderReadLine is `Reader.read_line`: on standard input, what
// `io.read_line` reads.
func ReaderReadLine(fr *Frame, r Reader) Result[Maybe[string], IOError] {
	if r.stream != streamStdin {
		return Err[Maybe[string]](IOError{Tag: TagIOClosed})
	}
	return ReadLine(fr)
}

// WriterWrite is `Writer.write`: data as it is.
func WriterWrite(fr *Frame, w Writer, data Bytes) Result[Unit, IOError] {
	return WriterWriteText(fr, w, string(data))
}

// WriterWriteText is std/io's private `write_text`, which `Writer.print`
// writes through.
func WriterWriteText(fr *Frame, w Writer, text string) Result[Unit, IOError] {
	switch w.stream {
	case streamStdout:
		writeOutput(fr, text)
	case streamStderr:
		WriteError(fr, text)
	default:
		return Err[Unit](IOError{Tag: TagIOClosed})
	}
	return Ok[Unit, IOError](Unit{})
}
