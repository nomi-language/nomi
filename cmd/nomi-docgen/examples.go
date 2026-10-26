package main

// The tour's Examples section: one page per Exercism exercise under
// tests/exercism, and an intro page with a table of them.
//
//	go run ./cmd/nomi-docgen -examples tests/exercism tour/src/content/docs/examples
//
// The pages are committed, since the tour's doctests and tour.expect read
// every page under tour/src/content/docs. TestExamplePagesAreCurrent fails
// while they differ from what this writes.

import (
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strconv"
	"strings"

	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/token"
)

// exercise is one directory of tests/exercism.
type exercise struct {
	slug        string
	title       string
	description string // NOTES.md's first paragraph, on one line
	specPath    string // `exercises/<slug>` in problem-specifications
	choices     string // the body of NOTES.md's `## Choices` section
	files       []exerciseFile
	chapters    []chapter
}

type exerciseFile struct {
	name string
	text string
}

// chapter is a tour chapter an example leans on.
type chapter struct {
	title string
	link  string
}

// The chapters an example's solution can lean on, in tour order.
var (
	chapterBindings   = chapter{"Bindings & Expressions", "/bindings-and-expressions/"}
	chapterFunctions  = chapter{"Functions & Lambdas", "/functions-and-lambdas/"}
	chapterPipes      = chapter{"Pipes", "/pipes/"}
	chapterScalars    = chapter{"Scalars & Strings", "/scalars-and-strings/"}
	chapterCollection = chapter{"Collections", "/collections/"}
	chapterIteration  = chapter{"Iteration & Loops", "/iteration-and-loops/"}
	chapterTypes      = chapter{"Structs, Enums, Distinct Types", "/structs-enums-distinct/"}
	chapterPatterns   = chapter{"Pattern Matching", "/pattern-matching/"}
	chapterGenerics   = chapter{"Generics", "/generics/"}
	chapterInterfaces = chapter{"Interfaces & Dispatch", "/interfaces-and-dispatch/"}
	chapterOrder      = []chapter{
		chapterBindings, chapterFunctions, chapterPipes, chapterScalars, chapterCollection, chapterIteration,
		chapterTypes, chapterPatterns, chapterGenerics, chapterInterfaces,
	}
)

const problemSpecsURL = "https://github.com/exercism/problem-specifications"

var adaptedLine = regexp.MustCompile(`^Adapted from Exercism problem-specifications \(MIT\), (exercises/[a-z0-9-]+)\.$`)

// examplePages answers every page the Examples section holds, by file name:
// `<slug>.md` per exercise under dir, and `index.md`.
func examplePages(dir string) (map[string]string, error) {
	entries, err := os.ReadDir(dir)
	if err != nil {
		return nil, err
	}
	var exercises []exercise
	for _, e := range entries {
		if !e.IsDir() {
			continue
		}
		ex, err := readExercise(filepath.Join(dir, e.Name()))
		if err != nil {
			return nil, err
		}
		exercises = append(exercises, ex)
	}
	if len(exercises) == 0 {
		return nil, fmt.Errorf("%s holds no exercises", dir)
	}
	pages := map[string]string{"index.md": renderExamplesIndex(exercises)}
	for _, ex := range exercises {
		pages[ex.slug+".md"] = renderExample(ex)
	}
	return pages, nil
}

func readExercise(dir string) (exercise, error) {
	ex := exercise{slug: filepath.Base(dir)}
	notes, err := os.ReadFile(filepath.Join(dir, "NOTES.md"))
	if err != nil {
		return ex, err
	}
	if err := parseNotes(&ex, string(notes)); err != nil {
		return ex, fmt.Errorf("%s/NOTES.md: %w", dir, err)
	}
	entries, err := os.ReadDir(dir)
	if err != nil {
		return ex, err
	}
	var solutions, tests, others []exerciseFile
	for _, e := range entries {
		if e.IsDir() {
			return ex, fmt.Errorf("%s: the generator does not take folders (%s)", dir, e.Name())
		}
		if e.Name() == "NOTES.md" {
			continue
		}
		data, err := os.ReadFile(filepath.Join(dir, e.Name()))
		if err != nil {
			return ex, err
		}
		f := exerciseFile{name: e.Name(), text: string(data)}
		switch {
		case strings.HasSuffix(f.name, "_test.nomi"):
			tests = append(tests, f)
		case strings.HasSuffix(f.name, ".nomi"):
			solutions = append(solutions, f)
		default:
			others = append(others, f)
		}
	}
	if len(solutions) == 0 || len(tests) == 0 {
		return ex, fmt.Errorf("%s: want a solution and a _test.nomi file", dir)
	}
	ex.files = append(append(append(ex.files, solutions...), tests...), others...)
	ex.chapters = chaptersOf(solutions)
	return ex, nil
}

// parseNotes reads a NOTES.md: its `# ` title, its first paragraph, its
// "Adapted from" line and its `## Choices` section. The other sections
// (Friction, Indexing) are the solution's design feedback and stay out of
// the tour.
func parseNotes(ex *exercise, notes string) error {
	lines := strings.Split(strings.ReplaceAll(notes, "\r\n", "\n"), "\n")
	if len(lines) == 0 || !strings.HasPrefix(lines[0], "# ") {
		return fmt.Errorf("the first line is not a `# ` title")
	}
	ex.title = strings.TrimSpace(strings.TrimPrefix(lines[0], "# "))
	i := 1
	for i < len(lines) && strings.TrimSpace(lines[i]) == "" {
		i++
	}
	var para []string
	for ; i < len(lines) && strings.TrimSpace(lines[i]) != ""; i++ {
		para = append(para, strings.TrimSpace(lines[i]))
	}
	ex.description = strings.Join(para, " ")
	if ex.description == "" {
		return fmt.Errorf("no first paragraph")
	}
	var choices []string
	inChoices := false
	for _, line := range lines[i:] {
		if m := adaptedLine.FindStringSubmatch(line); m != nil {
			ex.specPath = m[1]
		}
		if strings.HasPrefix(line, "## ") {
			inChoices = strings.TrimSpace(line) == "## Choices"
			continue
		}
		if inChoices {
			// Friction stays out of the page, so a pointer to it goes too.
			choices = append(choices, strings.ReplaceAll(line, " (see Friction)", ""))
		}
	}
	if ex.specPath == "" {
		return fmt.Errorf("no `Adapted from Exercism problem-specifications (MIT), exercises/<slug>.` line")
	}
	ex.choices = strings.TrimSpace(strings.Join(choices, "\n"))
	if ex.choices == "" {
		return fmt.Errorf("no `## Choices` section")
	}
	return nil
}

// chaptersOf derives the tour chapters a solution leans on from its tokens.
// Testing and Modules & Imports are left out: every example has a test file
// that imports its solution.
func chaptersOf(files []exerciseFile) []chapter {
	uses := map[chapter]bool{}
	for _, f := range files {
		toks := significantTokens(lexer.Lex(f.text))
		at := func(i int) token.Token {
			if i < len(toks) {
				return toks[i]
			}
			return token.Token{Type: token.EOF}
		}
		for i, t := range toks {
			next := at(i + 1)
			switch t.Type {
			case token.CAPTURE:
				uses[chapterFunctions] = true
			case token.FN:
				// A declaration is `fn name(` or `fn name<`; anything else
				// is a lambda.
				if next.Type != token.IDENT || (at(i+2).Type != token.LPAREN && at(i+2).Type != token.LT) {
					uses[chapterFunctions] = true
				} else if at(i+2).Type == token.LT {
					uses[chapterGenerics] = true
				}
				if next.Type == token.IDENT && at(i+2).Type == token.LPAREN && hasDefault(toks[i+2:]) {
					uses[chapterFunctions] = true
				}
			case token.PIPE, token.THEN, token.TAP:
				uses[chapterPipes] = true
			case token.STRING_START, token.TRIPLE_STRING_START, token.CODEPOINT_LITERAL:
				uses[chapterScalars] = true
			case token.IF, token.ONCE:
				uses[chapterBindings] = true
			case token.AND, token.OR:
				uses[chapterScalars] = true
			case token.PERCENT:
				if adjacent(t, next) && (next.Type == token.LBRACE || next.Type == token.LBRACKET) {
					uses[chapterCollection] = true
				} else {
					uses[chapterScalars] = true // the remainder operator
				}
			case token.DOTDOT, token.DOTDOTEQ:
				// A spread (`[x, ..rest]`) or a range (`1..10`).
				uses[chapterCollection] = true
			case token.HASH:
				if adjacent(t, next) {
					switch next.Type {
					case token.LBRACKET:
						uses[chapterCollection] = true
					case token.TYPE_IDENT, token.DOT:
						uses[chapterTypes] = true
					}
				}
			case token.STRUCT, token.ENUM, token.TYPE:
				uses[chapterTypes] = true
				if next.Type == token.TYPE_IDENT && at(i+2).Type == token.LT {
					uses[chapterGenerics] = true
				}
			case token.CASE, token.TRY:
				uses[chapterPatterns] = true
			case token.INTERFACE:
				uses[chapterInterfaces] = true
			case token.IMPL:
				// `impl Iface for Type`; an inherent `impl Type` is not dispatch.
				for j := i + 1; j < len(toks) && toks[j].Type != token.LBRACE; j++ {
					if toks[j].Type == token.FOR {
						uses[chapterInterfaces] = true
						break
					}
				}
			case token.IDENT:
				if t.Lexeme == "derive" && t.Col == 1 {
					uses[chapterInterfaces] = true
				}
			case token.TYPE_IDENT:
				if next.Type != token.DOT {
					break
				}
				switch t.Lexeme {
				case "String", "Int", "Float", "Decimal", "Bool":
					uses[chapterScalars] = true
				case "List", "Map", "Set", "Vector":
					uses[chapterCollection] = true
				case "Iter":
					uses[chapterIteration] = true
				case "Maybe", "Result":
					uses[chapterPatterns] = true
				}
			}
		}
	}
	var out []chapter
	for _, c := range chapterOrder {
		if uses[c] {
			out = append(out, c)
		}
	}
	return out
}

// significantTokens drops comments and layout tokens, so a token's
// neighbours are the code around it.
func significantTokens(toks []token.Token) []token.Token {
	out := toks[:0:0]
	for _, t := range toks {
		switch t.Type {
		case token.COMMENT, token.DOC_COMMENT, token.TEST_PROMPT, token.NEWLINE, token.BLANK_LINE:
			continue
		}
		out = append(out, t)
	}
	return out
}

// hasDefault reports whether the parameter list toks opens gives a
// parameter a default value (`name: String = "you"`).
func hasDefault(toks []token.Token) bool {
	depth := 0
	for _, t := range toks {
		switch t.Type {
		case token.LPAREN:
			depth++
		case token.RPAREN:
			depth--
			if depth == 0 {
				return false
			}
		case token.EQ:
			if depth == 1 {
				return true
			}
		}
	}
	return false
}

// adjacent reports whether b starts where a ends, with no space between.
func adjacent(a, b token.Token) bool {
	return a.EndLine == b.Line && a.EndCol == b.Col
}

func renderExample(ex exercise) string {
	var b strings.Builder
	fmt.Fprintf(&b, "---\ntitle: %s\ndescription: %s\n---\n\n", strconv.Quote(ex.title), strconv.Quote(ex.description))
	fmt.Fprintf(&b, "<!-- Generated by cmd/nomi-docgen from tests/exercism/%s. Edit the exercise, not this page. -->\n\n", ex.slug)
	fmt.Fprintf(&b, "%s\n\n", ex.description)
	fmt.Fprintf(&b, "Adapted from Exercism's [problem specification](%s/tree/main/%s) (MIT).\n\n", problemSpecsURL, ex.specPath)
	b.WriteString("```nomi-run\n")
	for i, f := range ex.files {
		if i > 0 {
			b.WriteString("\n")
		}
		fmt.Fprintf(&b, "// FILE: %s\n", f.name)
		b.WriteString(strings.TrimRight(f.text, "\n"))
		b.WriteString("\n")
	}
	b.WriteString("```\n\n")
	b.WriteString("## How it's written\n\n")
	b.WriteString(ex.choices)
	b.WriteString("\n")
	return b.String()
}

func renderExamplesIndex(exercises []exercise) string {
	var b strings.Builder
	b.WriteString(`---
title: Examples
description: Exercism exercises solved in Nomi, each with its tests, runnable in the page.
sidebar:
  label: About the examples
  order: 0
---

<!-- Generated by cmd/nomi-docgen from tests/exercism. Edit the exercises, not this page. -->

Each example is a small exercise solved in Nomi, with a test file that holds
every case the exercise defines. The editor opens on the solution, and the
test file is the next tab. Running the example runs the tests and shows the
report. Edit either file and the tests run again, so you can break a case and
see how the failure reads, or try another way to write the solution.

Every example leans on [Testing](/testing/) and
[Modules & Imports](/modules-and-imports/). The table lists the other
chapters each solution uses.

The exercises come from
[exercism/problem-specifications](https://github.com/exercism/problem-specifications),
MIT licence, Copyright (c) 2014, 2019, 2021 Exercism.

| Example | What it does | Chapters |
|---|---|---|
`)
	sorted := append([]exercise(nil), exercises...)
	sort.Slice(sorted, func(i, j int) bool { return sorted[i].slug < sorted[j].slug })
	for _, ex := range sorted {
		var links []string
		for _, c := range ex.chapters {
			links = append(links, fmt.Sprintf("[%s](%s)", c.title, c.link))
		}
		fmt.Fprintf(&b, "| [%s](/examples/%s/) | %s | %s |\n",
			ex.title, ex.slug, strings.ReplaceAll(ex.description, "|", `\|`), strings.Join(links, ", "))
	}
	return b.String()
}

// writeExamples writes the Examples pages into outDir and removes any other
// page there, so a removed exercise loses its page.
func writeExamples(exercismDir, outDir string) error {
	pages, err := examplePages(exercismDir)
	if err != nil {
		return err
	}
	if err := os.MkdirAll(outDir, 0o755); err != nil {
		return err
	}
	old, err := filepath.Glob(filepath.Join(outDir, "*.md"))
	if err != nil {
		return err
	}
	for _, path := range old {
		if _, keep := pages[filepath.Base(path)]; !keep {
			if err := os.Remove(path); err != nil {
				return err
			}
		}
	}
	for name, text := range pages {
		if err := os.WriteFile(filepath.Join(outDir, name), []byte(text), 0o644); err != nil {
			return err
		}
	}
	fmt.Printf("nomi-docgen: wrote %d example pages to %s\n", len(pages)-1, outDir)
	return nil
}
