//go:build js

package goside

// Describe in the browser answers only that it cannot run there: SQLite's
// official WebAssembly build is compiled without the column metadata
// (sqlite3_column_table_name and the rest) that describing a statement
// reads. sqlkit's prepare, which calls it, runs natively.
func Describe(migrations []Migration, statements []string) Description {
	return Description{
		Tables:     []Table{},
		Statements: []Statement{},
		Error:      "describing statements needs SQLite's column metadata, which its WebAssembly build leaves out: run `nomi tool sqlkit prepare` natively",
		Offset:     -1,
	}
}
