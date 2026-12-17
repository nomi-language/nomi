package analysis_test

import "testing"

// directoryImportsProject reaches files through a directory import: main
// writes `admin::users` and, after an edit, `admin::reports::daily`, and
// nothing else under views/admin is part of the program until it does.
func directoryImportsProject() incrementalProject {
	return incrementalProject{name: "directory imports", entry: "main", texts: map[string]string{
		"main": `import
    std::io
    views::admin
end

fn show(detail: admin::users.UserDetail) -> String
    admin::users.render(detail)
end

fn main()
    io.print(show(admin::users.UserDetail{name: "ada"}))
end
`,
		"views/admin/users": `pub struct UserDetail
    name: String
end

pub fn render(detail: UserDetail) -> String
    "<${detail.name}>"
end
`,
		"views/admin/reports/daily": `pub fn total() -> Int
    3
end
`,
	}}
}

// directoryImportsEdits add and remove the paths main writes below the
// directory's name, and edit a file it reaches.
var directoryImportsEdits = []editStep{
	replace("body only", "main", `name: "ada"`, `name: "grace"`),
	restore("body back", "main"),
	replace("a body reaches another file", "main", "    io.print(show(", "    io.print(admin::reports::daily.total())\n    io.print(show("),
	restore("the path removed", "main"),
	replace("a path that reaches no file", "main", "admin::users.render(detail)", "admin::user.render(detail)"),
	restore("the path back", "main"),
	replace("a reached file's signature", "views/admin/users", "pub fn render(detail: UserDetail) -> String", "pub fn render(detail: UserDetail, width: Int) -> String"),
	restore("the signature back", "views/admin/users"),
	replace("body only in a reached file", "views/admin/users", `"<${detail.name}>"`, `detail.name`),
	replace("every path removed", "main", "fn show(detail: admin::users.UserDetail) -> String\n    admin::users.render(detail)\nend\n", "fn show(detail: String) -> String\n    detail\nend\n"),
}

// TestDirectoryImportsIncrementalAndFromInterfaces holds the files a
// directory import reaches to the rules a file import's file is held to: an
// incremental recheck answers what a full check does, and so does a check of
// each file against interfaces.
func TestDirectoryImportsIncrementalAndFromInterfaces(t *testing.T) {
	p := directoryImportsProject()
	if errs := fullCheck(p, p.texts).Errors; len(errs["main"]) > 0 {
		t.Fatalf("the project does not check: %v", errs["main"])
	}
	t.Run("incremental", func(t *testing.T) {
		runChecked(t, p, directoryImportsEdits, newManager().RecheckWithOutcome)
	})
	t.Run("from interfaces", func(t *testing.T) {
		interfaceSteps(t, p, directoryImportsEdits)
	})
}

// fileImportsProject reaches files through paths below imported files'
// names: views/admin/users below views/admin, beside it, and std::jobs's
// nested module below std::jobs.
func fileImportsProject() incrementalProject {
	return incrementalProject{name: "paths below a file", entry: "main", texts: map[string]string{
		"main": `import
    std::io
    std::jobs
    views::admin
end

fn show(detail: admin::users.UserDetail) -> String
    admin::users.render(detail)
end

fn main()
    _ = jobs::testing.rules()
    io.print(show(admin::users.UserDetail{name: admin.title()}))
end
`,
		"views/admin": `pub fn title() -> String
    "ada"
end
`,
		"views/admin/users": `pub struct UserDetail
    name: String
end

pub fn render(detail: UserDetail) -> String
    "<${detail.name}>"
end
`,
	}}
}

// fileImportsEdits add and remove paths below the files' names, in a body
// and through an import in a block, and edit what they reach.
var fileImportsEdits = []editStep{
	replace("a block import's path", "main", "fn main()\n", "fn main()\n    import std::http\n\n    _ = http::testing.request\n"),
	restore("the block import removed", "main"),
	replace("the path below std::jobs removed", "main", "    _ = jobs::testing.rules()\n", ""),
	restore("the path back", "main"),
	replace("a path below a file that reaches no file", "main", "admin::users.render(detail)", "admin::user.render(detail)"),
	restore("that path back", "main"),
	replace("body only: the file's own member no longer named", "main", "admin.title()", `"grace"`),
	replace("a reached file's signature", "views/admin/users", "pub fn render(detail: UserDetail) -> String", "pub fn render(detail: UserDetail, width: Int) -> String"),
	restore("the signature back", "views/admin/users"),
}

// TestFileImportPathsIncrementalAndFromInterfaces holds the files a path
// below an imported file's name reaches to the same rules: an incremental
// recheck answers what a full check does, and so does a check of each file
// against interfaces.
func TestFileImportPathsIncrementalAndFromInterfaces(t *testing.T) {
	p := fileImportsProject()
	if errs := fullCheck(p, p.texts).Errors; len(errs["main"]) > 0 {
		t.Fatalf("the project does not check: %v", errs["main"])
	}
	t.Run("incremental", func(t *testing.T) {
		runChecked(t, p, fileImportsEdits, newManager().RecheckWithOutcome)
	})
	t.Run("from interfaces", func(t *testing.T) {
		interfaceSteps(t, p, fileImportsEdits)
	})
}
