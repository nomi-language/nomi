package rt

import (
	"context"
	"errors"
	"io"
	"os"
	"slices"
	"strings"
	"testing"
)

// TestReportExport writes what the test reporter prints for runs of every
// shape to the file NOMI_REPORT_EXPORT names, an absolute path, one JSON
// object to a line, for the Rust engine's reporter to print the same
// (rust/nomi-report/tests/differential.rs). Without the variable it is
// skipped. The cases are drawn from a fixed seed.
//
// A text is written as its bytes in base64, as TestTextExport writes one. A
// field that is empty is still written, and a failure a test does not have
// is left out.
func TestReportExport(t *testing.T) {
	exportCases(t, "NOMI_REPORT_EXPORT", "the test reporter's output", func(x *textExporter) {
		// Set here so that the test's end restores it (reportIn).
		t.Setenv("NOMI_COLOR", "never")
		r := &reportExporter{x}
		r.pickedRuns()
		r.runs()
		r.reports()
		r.formats()
		r.judgments()
		r.operands()
		r.tables()
	})
}

type reportExporter struct{ *textExporter }

// reportIn is what write prints with color off, and with color on.
func (x *reportExporter) reportIn(write func(w io.Writer) bool) (plain, color []byte, failed bool) {
	for _, mode := range []string{"never", "always"} {
		if err := os.Setenv("NOMI_COLOR", mode); err != nil {
			x.t.Fatal(err)
		}
		var b strings.Builder
		failed = write(&b)
		plain, color = color, []byte(b.String())
	}
	return plain, color, failed
}

// reportedCase is one test of a run: how it ended, what it wrote and how
// many `subtests` rows it ran.
type reportedCase struct {
	name   string
	err    error
	output string
	rows   int
}

func (c reportedCase) export() textCase {
	return textCase{"name": []byte(c.name), "failure": failureCase(c.err), "output": []byte(c.output), "rows": c.rows}
}

// test is c as the runner runs it: it writes its output and runs its rows
// under the case's capture, and a trap panics as the VM's does.
func (c reportedCase) test() Test {
	return Test{Name: c.name, Fn: func(fr *Frame) TestFailure {
		CaptureWrite(fr, c.output)
		if c.rows > 0 {
			EnterSubtests(fr)(c.rows)
		}
		if failure, ok := c.err.(TestFailure); ok {
			return failure
		}
		if c.err != nil {
			panic(c.err)
		}
		return nil
	}}
}

// run writes a run through RunTestsLabeled, which runs the tests, reports
// them and answers the exit status. An empty file is the tour's labeling,
// the bare name.
func (x *reportExporter) run(file string, cases []reportedCase) {
	tests, exported := []Test{}, []textCase{}
	for _, c := range cases {
		tests = append(tests, c.test())
		exported = append(exported, c.export())
	}
	label := func(name string) string { return TestName(file, name) }
	if file == "" {
		label = func(name string) string { return name }
	}
	plain, color, failed := x.reportIn(func(w io.Writer) bool {
		return RunTestsLabeled(context.Background(), w, label, tests) != 0
	})
	x.write("run", textCase{"file": []byte(file), "cases": exported, "plain": plain, "color": color, "failed": failed})
}

// failureCase is err as the Rust test reads it: its type, and that type's
// fields.
func failureCase(err error) textCase {
	switch e := err.(type) {
	case nil:
		return textCase{"type": "none"}
	case *AssertionFailure:
		return assertionCase(e)
	case *EarlyReturnFailure:
		return textCase{"type": "early", "line": e.Line, "expr": []byte(e.Expr), "value": []byte(e.Value)}
	}
	return textCase{"type": "fault", "text": []byte(err.Error())}
}

func stageCases(stages []AssertionPipelineStage) []textCase {
	out := []textCase{}
	for _, s := range stages {
		out = append(out, textCase{"expr": []byte(s.Expr), "value": []byte(s.Value)})
	}
	return out
}

func valueCases(values []AssertionValueContext) []textCase {
	out := []textCase{}
	for _, v := range values {
		out = append(out, textCase{"expr": []byte(v.Expr), "value": []byte(v.Value), "pipeline": stageCases(v.Pipeline)})
	}
	return out
}

func detailCases(details []AssertionDetailContext) []textCase {
	out := []textCase{}
	for _, d := range details {
		out = append(out, textCase{"label": []byte(d.Label), "value": []byte(d.Value)})
	}
	return out
}

func subtestCases(subtests []SubtestFailure) []textCase {
	out := []textCase{}
	for _, s := range subtests {
		out = append(out, textCase{"row": []byte(s.Row), "failure": assertionCase(s.Failure)})
	}
	return out
}

// bindingCases is the binding in a list, or an empty list.
func bindingCases(b *AssertionBindingContext) []textCase {
	if b == nil {
		return []textCase{}
	}
	return []textCase{{"name": []byte(b.Name), "expr": []byte(b.Expr), "value": []byte(b.Value), "pipeline": stageCases(b.Pipeline)}}
}

func assertionCase(e *AssertionFailure) textCase {
	diff := []textCase{}
	if d := e.Diff; d != nil {
		diff = append(diff, textCase{
			"actual_expr": []byte(d.ActualExpr), "actual": []byte(d.Actual),
			"expected_expr": []byte(d.ExpectedExpr), "expected": []byte(d.Expected),
			"expected_line": d.ExpectedLine, "header": []byte(d.Header),
		})
	}
	return textCase{
		"type": "assertion", "line": e.Line, "keyword": []byte(e.Keyword), "expr": []byte(e.Expr),
		"actual": []byte(e.Actual), "reason": []byte(e.Reason), "binding": bindingCases(e.Binding),
		"values": valueCases(e.Values), "details": detailCases(e.Details), "diff": diff,
		"subtests": subtestCases(e.Subtests),
	}
}

// pickedRuns are the runs a reader would write down first: none at all, and
// one of each way a test ends.
func (x *reportExporter) pickedRuns() {
	const file = "shop/cart_test.nomi"
	assertion := &AssertionFailure{Line: 14, Keyword: "assert", Expr: "total == 5", Reason: "assertion failed",
		Values: []AssertionValueContext{{Expr: "total", Value: "4"}}}
	poem := StringDiff("poem()", "roses\tred\nviolets \"blue\" \n", "\"\"\"\n    roses red\n    violets\n    \"\"\"", "roses red\nviolets\n")
	poem.ExpectedLine = 21
	long := numberedLines(1, 40)
	changed := strings.Replace(strings.Replace(long, "line 9\n", "l\u00edne 9 \u2744\ufe0f\n", 1), "line 30\n", "", 1)
	table := func(total int, rows ...string) *AssertionFailure {
		var failed []SubtestFailure
		for _, row := range rows {
			failed = append(failed, SubtestFailure{Row: row, Failure: assertion})
		}
		return SubtestsFailure(9, "cases", total, failed)
	}
	failures := []error{
		nil, assertion, table(4, `("abc", True)`, "2"), table(1, `"empty input"`),
		SubtestsFailure(9, "cases", 2, []SubtestFailure{{Row: "0", Failure: SubtestNameTrapFailure(9, `"${10 / n}"`, "line 9: division by zero")}}),
		// A row that ended with a helper's own `subtests` failure.
		SubtestsFailure(9, "cases", 2, []SubtestFailure{{Row: "0", Failure: table(3, "1", "2")}}),
		&AssertionFailure{Line: 3, Keyword: "assert", Expr: "poem() == \"\"\" lines 21-22 \"\"\"", Reason: "assertion failed", Diff: poem,
			Values: []AssertionValueContext{{Expr: "poem()", Value: StringLiteral(poem.Actual)}}},
		&AssertionFailure{Line: 3, Keyword: "assert", Expr: "a == b", Reason: "assertion failed", Diff: StringDiff("a", changed, "b", long)},
		&AssertionFailure{Line: 3, Keyword: "assert", Expr: "io.replay(script, main)", Reason: "the transcripts differ", Actual: "a\n",
			Diff: &AssertionStringDiff{Actual: "a\n", Expected: "b\n", Header: ReplayDiffHeader("main")}},
		&AssertionFailure{Line: 3, Keyword: "assert", Expr: "assert Ok(_) = parse(\"żółw\")", Reason: "pattern did not match", Actual: `Err("no \u{1F422}")`},
		&EarlyReturnFailure{Line: 46, Expr: "try parse(-1)", Value: `Err("negative -1")`},
		&EarlyReturnFailure{Expr: "raw\n|> try parse()", Value: "None"},
		&EarlyReturnFailure{Line: 5, Value: "None"},
		&Error{Msg: "line 26: division by zero", Line: 26},
		&Error{Msg: "stopped after 10s\nat main_test.nomi:4\n\nhelp: `nomi test --timeout <duration>`\n"},
		&Error{},
	}
	x.run(file, nil)
	x.run("", nil)
	var all []reportedCase
	for _, err := range failures {
		for _, rows := range []int{0, 1, 9} {
			for _, output := range []string{"", "\n", "printed", "one\n\n  two\n", "\x1b[2mdbg\x1b[0m line 4: x = 1\n\n", "\xff\u00a0\n"} {
				c := reportedCase{"adds żółw 👩‍💻", err, output, rows}
				all = append(all, c)
				x.run(file, []reportedCase{c})
			}
		}
	}
	x.run(file, all)
	x.run("", all)
	x.run(file, []reportedCase{{}})
	x.run("", []reportedCase{{}})
}

func numberedLines(first, last int) string {
	var b strings.Builder
	for i := first; i <= last; i++ {
		b.WriteString("line " + IntToString(SmallInt(int64(i))) + "\n")
	}
	return b.String()
}

func (x *reportExporter) some(n int) int { return x.rnd.Intn(n + 1) }

func (x *reportExporter) chance(percent int) bool { return x.rnd.Intn(100) < percent }

// source is an expression as a report may be handed one: names and calls,
// source of several lines, and texts at the edges of the rules that read it.
func (x *reportExporter) source() string {
	switch x.rnd.Intn(4) {
	case 0:
		return x.mixed(x.some(4), textPieces...)
	case 1:
		lines := []string{}
		for range 1 + x.some(4) {
			lines = append(lines, x.pick([]string{"", "  ", "\t", "\u00a0\u3000", "\u200b", "case n", "    1 -> True", "|> assert", "  |> check ", "|> f()", "end"}))
		}
		return strings.Join(lines, "\n")
	}
	return x.pick([]string{"", "x", "assert", "assert x", " refute  x", "check\tx", "asserts", "subtests", "main", "util.double", "even?",
		"a.b_c.main", "x²", "x٣", "é.main", ".main", "main.", "f(main)", "[1, 2, 3]", "actual == expected", "\"a b\""})
}

func (x *reportExporter) keyword() string {
	return x.pick([]string{"assert", "refute", "check", "subtests", "", "assert"})
}

// value is a rendered value. sides are strings a diff shows, which a row may
// repeat with other whitespace at its line ends.
func (x *reportExporter) value(sides ...string) string {
	if len(sides) > 0 && x.chance(60) {
		s := x.pick(sides)
		switch x.rnd.Intn(4) {
		case 0:
			s = strings.ReplaceAll(s, "\n", " \t\r\n") + "\n\n"
		case 1:
			s = strings.TrimRight(s, "\n")
		case 2:
			s = " " + s
		}
		return StringLiteral(s)
	}
	switch x.rnd.Intn(3) {
	case 0:
		return x.mixed(x.some(5), textPieces...)
	case 1:
		return StringLiteral(x.mixed(x.some(5), textPieces...))
	}
	return x.pick([]string{"", "1", "True", "None", "<func: main>", "<func: double>", "<func: even?>", "<func: x²>", "<func: x٣>", "<func: >", "Point{x: 1}", `"a`})
}

// operand is a direct row, whose value names its own function more often
// than chance would have it.
func (x *reportExporter) operand(sides ...string) AssertionValueContext {
	v := AssertionValueContext{Expr: x.source(), Value: x.value(sides...)}
	if x.chance(20) {
		v.Value = FunctionRowText(v.Expr[strings.LastIndexByte(v.Expr, '.')+1:])
	}
	return v
}

// stages is a pipeline whose stages mostly continue the one before.
func (x *reportExporter) stages(n int) []AssertionPipelineStage {
	var out []AssertionPipelineStage
	expr := x.source()
	for range n {
		out = append(out, AssertionPipelineStage{Expr: expr, Value: x.value()})
		switch x.rnd.Intn(7) {
		case 0:
			expr = x.source()
		case 1:
			expr += "\n" + x.source()
		case 2:
			if x.chance(50) {
				expr += "\n|>" + x.source()
			} // or the same stage again
		default:
			expr += "\n|> " + x.pick([]string{"f()", "check", "Iter.map(fn n ->\n  n\nend)"})
		}
	}
	return out
}

// diffSides is an expected and an actual text that share most of their
// lines.
func (x *reportExporter) diffSides() (expected, actual string) {
	words := []string{"", "a", "b", "total: 5", "total: 5 ", "tab\t", "cr\r", "żółw", "👩‍💻", "\u00a0"}
	n := x.some(25)
	if x.chance(2) {
		n = 1500
	}
	var e, a []string
	for range n {
		w := x.pick(words)
		if x.chance(85) || n == 1500 {
			e = append(e, w)
		}
		if n == 1500 {
			w = x.pick(words)
		}
		if x.chance(85) {
			a = append(a, w)
		}
	}
	ends := []string{"", "\n", "\n", "\n"}
	return strings.Join(e, "\n") + x.pick(ends), strings.Join(a, "\n") + x.pick(ends)
}

func (x *reportExporter) binding() *AssertionBindingContext {
	if !x.chance(25) {
		return nil
	}
	return &AssertionBindingContext{Name: "x", Expr: x.source(), Value: x.value(), Pipeline: x.stages(max(0, x.some(5)-2))}
}

func (x *reportExporter) values(sides ...string) []AssertionValueContext {
	var out []AssertionValueContext
	for range max(0, x.some(5)-1) {
		v := x.operand(sides...)
		if x.chance(25) {
			v.Pipeline = x.stages(1 + x.some(3))
		}
		out = append(out, v)
	}
	return out
}

func (x *reportExporter) details() []AssertionDetailContext {
	var out []AssertionDetailContext
	for range max(0, x.some(4)-2) {
		out = append(out, AssertionDetailContext{Label: x.source(), Value: x.value()})
	}
	return out
}

// assertion is a failure with any of a report's parts. depth is how many
// levels of `subtests` it may hold.
func (x *reportExporter) assertion(depth int) *AssertionFailure {
	if depth > 0 && x.chance(30) {
		var failed []SubtestFailure
		for range 1 + x.some(3) {
			row := SubtestFailure{Row: x.value(), Failure: x.assertion(depth - 1)}
			if x.chance(10) {
				row.Failure = SubtestNameTrapFailure(x.some(3), x.source(), x.pick([]string{"", "line 1: ", "line 2: ", "line 12: "})+x.source())
			}
			failed = append(failed, row)
		}
		return SubtestsFailure(x.some(2000), x.source(), len(failed)+x.some(2), failed)
	}
	e := &AssertionFailure{Line: x.some(2000), Keyword: x.keyword(), Expr: x.source(), Reason: x.pick([]string{"assertion failed", "refute failed", "", "too low:\n  żółw"}),
		Binding: x.binding(), Details: x.details()}
	if x.chance(30) {
		e.Actual = x.value()
	}
	if x.chance(30) {
		expected, actual := x.diffSides()
		e.Diff = &AssertionStringDiff{ActualExpr: x.source(), Actual: actual, ExpectedExpr: x.source(), Expected: expected}
		if x.chance(50) {
			e.Diff.ExpectedLine = 1 + x.some(1200)
		}
		if x.chance(20) {
			e.Diff.Header = ReplayDiffHeader(x.source())
		}
		e.Values = x.values(expected, actual)
	} else {
		e.Values = x.values()
	}
	return e
}

func (x *reportExporter) failure() error {
	switch x.rnd.Intn(8) {
	case 0:
		return &EarlyReturnFailure{Line: x.some(2) * 40, Expr: x.source(), Value: x.value()}
	case 1:
		return &Error{Msg: x.pick([]string{"", "line 4: "}) + x.source()}
	}
	return x.assertion(2)
}

func (x *reportExporter) reported() reportedCase {
	c := reportedCase{name: x.mixed(x.some(4), textPieces...)}
	if x.chance(60) {
		c.err = x.failure()
	}
	if x.chance(30) {
		c.output = x.mixed(x.some(12), textPieces[0], textPieces[1], invalidPieces, []string{"\n", "\n\n", "\x1b[32mok\x1b[0m"})
	}
	if x.chance(30) {
		c.rows = 1 + x.some(5)
	}
	return c
}

func (x *reportExporter) runs() {
	for range 6000 {
		var cases []reportedCase
		for range x.some(4) {
			cases = append(cases, x.reported())
		}
		x.run(x.pick([]string{"", "a_test.nomi", "żółw/a b_test.nomi"}), cases)
	}
}

// ownLines and rendered are the two errors WriteFailLine sets below the
// name.
type ownLines struct{ error }

func (ownLines) OwnLines() bool { return true }

type rendered struct{ error }

func (r rendered) Render(w io.Writer) { _, _ = io.WriteString(w, r.Error()) }

// reports writes the reporter's own calls, some of which no run of one file
// makes: a test that did not run, a blocked one, and a file that did not
// load.
func (x *reportExporter) reports() {
	type call struct {
		exported textCase
		make     func(r *TestReporter)
	}
	result := func() call {
		c := x.reported()
		return call{
			textCase{"call": "result", "case": c.export()},
			func(r *TestReporter) { r.Result(c.name, c.err, c.output, CountCases(c.rows, c.err)) },
		}
	}
	unchanged := func() call {
		name, rows := x.source(), max(0, x.some(6)-3)
		count := CaseCount{Subtests: rows > 0, Cases: rows, Decided: DecidedUnchanged}
		return call{
			textCase{"call": "unchanged", "name": []byte(name), "rows": rows},
			func(r *TestReporter) { r.Result(name, nil, "", count) },
		}
	}
	blocked := func() call {
		name, output := x.source(), x.pick([]string{"", "before\n", "a\n\nb"})
		var reasons []string
		exported := [][]byte{}
		for range x.some(3) {
			reason := x.source()
			reasons, exported = append(reasons, reason), append(exported, []byte(reason))
		}
		return call{
			textCase{"call": "blocked", "name": []byte(name), "reasons": exported, "output": []byte(output)},
			func(r *TestReporter) { r.Blocked(name, reasons, output) },
		}
	}
	fail := func() call {
		name, text, as := x.source(), x.source(), x.pick([]string{"text", "lines", "rendered"})
		err := errors.New(text)
		switch as {
		case "lines":
			err = ownLines{err}
		case "rendered":
			err = rendered{err}
		}
		return call{
			textCase{"call": "fail", "name": []byte(name), "text": []byte(text), "as": as},
			func(r *TestReporter) { r.Fail(name, err) },
		}
	}
	report := func(calls ...call) {
		exported := []textCase{}
		for _, c := range calls {
			exported = append(exported, c.exported)
		}
		plain, color, failed := x.reportIn(func(w io.Writer) bool {
			r := NewTestReporter(w)
			for _, c := range calls {
				c.make(r)
			}
			return r.Summary()
		})
		x.write("report", textCase{"calls": exported, "plain": plain, "color": color, "failed": failed})
	}
	kinds := []func() call{result, unchanged, blocked, fail}
	for _, kind := range kinds {
		for range 100 {
			report(kind())
		}
	}
	for range 3000 {
		// Some reports lack a kind, since the summary's word depends on which
		// are there.
		from := slices.Clone(kinds)
		x.rnd.Shuffle(len(from), func(i, j int) { from[i], from[j] = from[j], from[i] })
		from = from[:1+x.rnd.Intn(len(from))]
		var calls []call
		for range x.some(6) {
			calls = append(calls, from[x.rnd.Intn(len(from))]())
		}
		report(calls...)
	}
}

func (x *reportExporter) formats() {
	for range 3000 {
		e := x.assertion(2)
		if x.chance(10) {
			e.Line = -e.Line
		}
		x.write("format", textCase{"failure": failureCase(e), "text": []byte(FormatAssertionFailure(e))})
	}
	for range 300 {
		e := &EarlyReturnFailure{Line: x.some(2) - 1, Expr: x.source(), Value: x.value()}
		x.write("format", textCase{"failure": failureCase(e), "text": []byte(FormatEarlyReturnFailure(e))})
	}
}

// judgments writes the failure each kind of subject gives each keyword, or
// none.
func (x *reportExporter) judgments() {
	keywords := []AssertionSite{{}, {Refute: true}, {Check: true}}
	for i := range 3000 {
		site := keywords[i%3]
		site.Line, site.Expr = x.some(2000), x.source()
		binding, values := x.binding(), x.values()
		c := textCase{"line": site.Line, "keyword": site.Keyword(), "expr": []byte(site.Expr),
			"binding": bindingCases(binding), "values": valueCases(values)}
		var got *AssertionFailure
		held := x.chance(50)
		switch x.rnd.Intn(4) {
		case 0:
			c["subject"], c["held"] = "bool", held
			got = site.JudgeBool(held, binding, values)
		case 1:
			actual := x.value()
			c["subject"], c["held"], c["actual"] = "shape", held, []byte(actual)
			if !site.Holds(held) {
				got = site.ShapeFailure(actual, binding, values)
			}
		case 2:
			actual := x.value()
			c["subject"], c["actual"] = "pattern", []byte(actual)
			got = site.Failure("pattern did not match", actual, binding, values)
		case 3:
			c["subject"], c["held"] = "assertable", held
			var answer *AssertableDetails
			if !held {
				answer = &AssertableDetails{Reason: x.pick([]string{"", "values were not equal"}), Details: x.details()}
				answer.Expected, answer.Actual = x.diffSides()
				answer.HasExpected = x.chance(60)
				switch {
				case !answer.HasExpected:
					answer.Expected = ""
				case x.chance(30):
					answer.Expected = answer.Actual
				}
				c["reason"], c["actual"], c["details"] = []byte(answer.Reason), []byte(answer.Actual), detailCases(answer.Details)
				c["has_expected"], c["expected"] = answer.HasExpected, []byte(answer.Expected)
			}
			got = site.JudgeAssertable(answer, binding, values)
		}
		// A nil *AssertionFailure in an error is not nil.
		c["failure"] = failureCase(got.Failure())
		x.write("judge", c)
	}
}

func (x *reportExporter) operands() {
	for range 1000 {
		expr, value, suppress, literal := x.source(), x.value(), x.chance(50), x.chance(50)
		if x.chance(30) {
			value = expr
		}
		var rows []AssertionValueContext
		RecordOperand(&rows, expr, value, suppress, literal)
		x.write("operand", textCase{"expr": []byte(expr), "value": []byte(value), "suppress": suppress,
			"literal": literal, "rows": valueCases(rows)})
	}
}

// tables writes the failure a `subtests` statement makes of its failed rows,
// and the failure of a row whose name trapped.
func (x *reportExporter) tables() {
	for range 300 {
		failed := []SubtestFailure{}
		for range x.some(3) {
			failed = append(failed, SubtestFailure{Row: x.value(), Failure: x.assertion(0)})
		}
		line, rows, total := x.some(2000), x.source(), len(failed)+x.some(2)
		got := SubtestsFailure(line, rows, total, failed)
		x.write("subtests", textCase{"line": line, "expr": []byte(rows), "total": total,
			"failed": subtestCases(failed), "failure": failureCase(got.Failure())})
	}
	for range 300 {
		line, expr := x.some(20), x.source()
		trap := x.pick([]string{"", "line 1: ", "line 2: line 2: ", "line 12: ", "line 1:"}) + x.source()
		x.write("name_trap", textCase{"line": line, "expr": []byte(expr), "trap": []byte(trap),
			"failure": failureCase(SubtestNameTrapFailure(line, expr, trap))})
	}
}
