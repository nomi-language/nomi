//go:build !js

package goside

import (
	"slices"
	"strings"
	"testing"
)

// The tests of what only the native build does: Describe (SQLite's
// WebAssembly build has no column metadata) and file databases.

var schema = []Migration{
	{Path: "1.sql", Text: "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT NOT NULL UNIQUE, name TEXT);\n" +
		"CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users (id), total DECIMAL(12, 2) NOT NULL);"},
	{Path: "2.sql", Text: "ALTER TABLE orders ADD COLUMN shipped_on DATE;"},
}

// SQLite's column metadata names each result column's table column, its
// declared type and whether it is NOT NULL; an expression has none.
func TestDescribe_ColumnsComeWithTheirTableColumns(t *testing.T) {
	d := Describe(schema, []string{"SELECT o.id, u.email, u.name, count(*) AS n FROM orders o JOIN users u ON u.id = o.user_id WHERE o.id = ?1"})
	if d.Error != "" {
		t.Fatalf("describe: %s", d.Error)
	}
	s := d.Statements[0]
	want := []Column{
		{Name: "id", Declared: "INTEGER", Table: "orders", Origin: "id", NotNull: true},
		{Name: "email", Declared: "TEXT", Table: "users", Origin: "email", NotNull: true},
		{Name: "name", Declared: "TEXT", Table: "users", Origin: "name"},
		{Name: "n"},
	}
	if !slices.Equal(s.Columns, want) || s.Params != 1 {
		t.Errorf("got %+v, %d params", s.Columns, s.Params)
	}
}

// The query plan marks the table a LEFT JOIN may leave out.
func TestDescribe_PlanMarksTheLeftJoinedTable(t *testing.T) {
	d := Describe(schema, []string{"SELECT u.email, o.id FROM users u LEFT JOIN orders o ON o.user_id = u.id"})
	plan := strings.Join(d.Statements[0].Plan, "\n")
	if !strings.Contains(plan, "o ") || !strings.Contains(plan, "LEFT-JOIN") {
		t.Errorf("plan:\n%s", plan)
	}
}

// A statement SQLite rejects is its message and the byte it names; a
// migration it rejects stops the description at that migration.
func TestDescribe_Errors(t *testing.T) {
	d := Describe(schema, []string{"SELECT nope FROM users"})
	if s := d.Statements[0]; s.Error != "no such column: nope" || s.Offset != 7 {
		t.Errorf("got %q at %d", s.Error, s.Offset)
	}
	d = Describe([]Migration{{Path: "1.sql", Text: "CREATE TABLE a (n INTEGER);\nCREATE TABLE b (n INTEGER REFERENCES;"}}, nil)
	if d.Error == "" || d.Migration != "1.sql" || d.Offset < 28 {
		t.Errorf("got %+v", d)
	}
}

// Each migration that creates or changes a column is recorded with it.
func TestDescribe_ColumnsKnowTheirMigration(t *testing.T) {
	d := Describe(schema, nil)
	for _, table := range d.Tables {
		for _, c := range table.Columns {
			want := "1.sql"
			if c.Name == "shipped_on" {
				want = "2.sql"
			}
			if c.Migration != want {
				t.Errorf("%s.%s: migration %q, want %q", table.Name, c.Name, c.Migration, want)
			}
		}
	}
}

// A file database waits for a lock rather than failing at once.
func TestOpen_FileDatabaseWaitsForALock(t *testing.T) {
	c, err := Open(t.TempDir() + "/x.db")
	if err != nil {
		t.Fatal(err)
	}
	defer Close(c)
	got := Run(c, 0, 0, []string{"PRAGMA busy_timeout"}, nil)
	if got.Failure.Kind != FailNone || len(got.Rows) != 1 || got.Rows[0][0].Int != 5000 {
		t.Errorf("busy_timeout: %+v", got)
	}
}
