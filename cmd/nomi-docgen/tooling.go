package main

// The site's Tooling section: docs/tooling.md as one page per `##` section,
// an index listing every page and its `###` sections, and the section's
// sidebar (_sidebar.json), which tour/astro.config.mjs reads.
//
//	go run ./cmd/nomi-docgen -tooling docs/tooling.md tour/src/content/docs/tooling
//
// It is read and rendered as Writing Nomi is (style.go), without numbered
// rules: a page is named after its heading (`## Running tests` is
// running-tests.md, served at /tooling/running-tests/), its headings move
// one level up, `spec §N *Heading*` links the Specification page, a link
// into the document (`#anchor`) goes to the page its heading landed on, and
// a link to another file in the repository goes to GitHub. The pages are
// generated and gitignored (scripts/build-tour-wasm.sh writes them).

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

// toolingSite is the section's path on the site.
const toolingSite = "/tooling/"

const toolingGenerateCommand = "go run ./cmd/nomi-docgen -tooling docs/tooling.md tour/src/content/docs/tooling"

// toolingPages answers every file the Tooling section holds, by file name,
// and each reference that names no section or heading.
func toolingPages(toolingPath, specPath string) (map[string]string, []string, error) {
	doc, err := readGuide(toolingPath, specPath, &styleDoc{site: toolingSite, file: "tooling.md"})
	if err != nil {
		return nil, nil, err
	}
	type item struct {
		Label string `json:"label"`
		Link  string `json:"link"`
	}
	pages := map[string]string{}
	sidebar := []item{{"Overview", toolingSite}}
	var index strings.Builder
	index.WriteString("---\ntitle: Tooling\n")
	index.WriteString("description: \"The nomi command and its flags, nomi.toml, modules and dependencies, the test runner, builds, Go bindings, environment variables and editor support.\"\n---\n\n")
	fmt.Fprintf(&index, "<!-- Generated from docs/tooling.md by `%s`. Do not edit. -->\n\n", toolingGenerateCommand)
	index.WriteString(doc.render(doc.preamble, nil))
	index.WriteString("\nThese pages are generated from [`docs/tooling.md`](" + styleRepo + "docs/tooling.md) in the repository.\n")
	for _, t := range doc.topics {
		sections := toolingSections(t)
		var page strings.Builder
		fmt.Fprintf(&page, "---\ntitle: %s\n", yamlString(headingText(t.title)))
		if len(sections) > 0 {
			titles := make([]string, len(sections))
			for i, s := range sections {
				titles[i] = plainText(s.title)
			}
			fmt.Fprintf(&page, "description: %s\n", yamlString("Nomi tooling: "+strings.Join(titles, "; ")+"."))
		}
		fmt.Fprintf(&page, "---\n\n<!-- Generated from docs/tooling.md by `%s`. Do not edit. -->\n\n", toolingGenerateCommand)
		page.WriteString(doc.render(t.body, t))
		pages[t.slug+".md"] = page.String()
		sidebar = append(sidebar, item{headingText(t.title), toolingSite + t.slug + "/"})
		fmt.Fprintf(&index, "\n## [%s](%s%s/)\n", t.title, toolingSite, t.slug)
		if len(sections) > 0 {
			index.WriteString("\n")
		}
		for _, s := range sections {
			fmt.Fprintf(&index, "- [%s](%s)\n", s.title, styleTarget{t, s.anchor}.link(nil))
		}
	}
	pages["index.md"] = index.String()
	side, err := json.MarshalIndent(sidebar, "", "\t")
	if err != nil {
		return nil, nil, err
	}
	pages[sidebarFile] = string(side) + "\n"
	return pages, append(doc.unresolved, doc.spec.unresolved...), nil
}

type toolingSection struct {
	title  string // the `###` heading's text
	anchor string // its id on its page
}

// toolingSections answers topic t's `###` headings with their anchors on its
// page, which every heading below the page's title takes in turn.
func toolingSections(t *styleTopic) []toolingSection {
	slugs := newSlugger()
	var out []toolingSection
	for _, l := range t.body {
		if l.fence {
			continue
		}
		m := specSubheading.FindStringSubmatch(l.text)
		if m == nil || len(m[1]) < 3 {
			continue
		}
		anchor := slugs.slug(headingText(m[2]))
		if len(m[1]) == 3 {
			out = append(out, toolingSection{strings.TrimSpace(m[2]), anchor})
		}
	}
	return out
}

// writeTooling writes the Tooling pages for docs/tooling.md at toolingPath,
// whose spec references name the spec.md beside it.
func writeTooling(toolingPath, outDir string) error {
	specPath := filepath.Join(filepath.Dir(toolingPath), "spec.md")
	pages, unresolved, err := toolingPages(toolingPath, specPath)
	if err != nil {
		return err
	}
	if len(unresolved) > 0 {
		// TestToolingReferencesResolve fails on these.
		fmt.Fprintf(os.Stderr, "nomi-docgen: %s: these references name no section or heading: %s\n", toolingPath, strings.Join(unresolved, "; "))
	}
	if err := writeGeneratedPages(outDir, pages); err != nil {
		return err
	}
	fmt.Printf("nomi-docgen: wrote %d Tooling pages to %s\n", len(pages)-1, outDir)
	return nil
}
