//go:build !js

package goside

import (
	"strings"
	"unsafe"

	"modernc.org/libc"
	sqlite3 "modernc.org/sqlite/lib"
)

// Describe applies the migrations, in the order given, to a fresh
// in-memory database, and describes each statement against the schema
// they build. It uses SQLite's column metadata (sqlite3_column_table_name,
// sqlite3_column_origin_name, sqlite3_table_column_metadata), which
// modernc.org/sqlite compiles in, and sqlite3_error_offset for errors.
// SQLite's official WebAssembly build leaves the column metadata out, so
// the browser build has no Describe of its own (describe_js.go); sqlkit's
// prepare, its one caller, runs natively.
func Describe(migrations []Migration, statements []string) Description {
	d := Description{Tables: []Table{}, Statements: []Statement{}, Offset: -1}
	db, err := openRaw()
	if err != nil {
		d.Error = err.Error()
		return d
	}
	defer db.close()

	created := map[string]string{}
	changed := map[string]string{}
	for _, m := range migrations {
		if msg, offset := db.execAll(m.Text); msg != "" {
			d.Error, d.Migration, d.Offset = msg, m.Path, offset
			return d
		}
		for _, t := range db.tables() {
			if _, ok := created[t.Name]; !ok {
				created[t.Name] = m.Path
			}
			for _, c := range t.Columns {
				key := t.Name + "\x00" + c.Name + "\x00" + c.Declared
				if _, ok := changed[key]; !ok {
					changed[key] = m.Path
				}
			}
		}
	}
	for _, t := range db.tables() {
		t.Migration = created[t.Name]
		for i, c := range t.Columns {
			t.Columns[i].Migration = changed[t.Name+"\x00"+c.Name+"\x00"+c.Declared]
		}
		d.Tables = append(d.Tables, t)
	}
	for _, s := range statements {
		d.Statements = append(d.Statements, db.describe(s))
	}
	return d
}

type rawDB struct {
	tls *libc.TLS
	db  uintptr
}

func openRaw() (*rawDB, error) {
	tls := libc.NewTLS()
	r := &rawDB{tls: tls}
	name, err := libc.CString(":memory:")
	if err != nil {
		tls.Close()
		return nil, err
	}
	defer libc.Xfree(tls, name)
	p := libc.Xmalloc(tls, 8)
	defer libc.Xfree(tls, p)
	flags := int32(sqlite3.SQLITE_OPEN_READWRITE | sqlite3.SQLITE_OPEN_CREATE | sqlite3.SQLITE_OPEN_MEMORY)
	if rc := sqlite3.Xsqlite3_open_v2(tls, name, p, flags, 0); rc != sqlite3.SQLITE_OK {
		tls.Close()
		return nil, errString(rc)
	}
	r.db = *(*uintptr)(cmem(p))
	sqlite3.Xsqlite3_extended_result_codes(tls, r.db, 1)
	r.execAll("PRAGMA foreign_keys = ON")
	return r, nil
}

type rcError string

func (e rcError) Error() string { return string(e) }

func errString(rc int32) error {
	return rcError("SQLite result code " + codeName(int(rc)))
}

func (r *rawDB) close() {
	sqlite3.Xsqlite3_close_v2(r.tls, r.db)
	r.tls.Close()
}

func (r *rawDB) errmsg() string {
	return libc.GoString(sqlite3.Xsqlite3_errmsg(r.tls, r.db))
}

// prepareEach prepares each statement of text in turn and calls f with
// it and the byte offset where it starts, then finalizes it. It answers
// the first error and its byte offset in text.
func (r *rawDB) prepareEach(text string, f func(stmt uintptr, start int) (string, int)) (string, int64) {
	base, err := libc.CString(text)
	if err != nil {
		return err.Error(), -1
	}
	defer libc.Xfree(r.tls, base)
	pstmt := libc.Xmalloc(r.tls, 8)
	defer libc.Xfree(r.tls, pstmt)
	ptail := libc.Xmalloc(r.tls, 8)
	defer libc.Xfree(r.tls, ptail)
	cur := base
	end := base + uintptr(len(text))
	for cur < end {
		start := int(cur - base)
		rc := sqlite3.Xsqlite3_prepare_v2(r.tls, r.db, cur, -1, pstmt, ptail)
		if rc != sqlite3.SQLITE_OK {
			offset := int64(-1)
			if o := sqlite3.Xsqlite3_error_offset(r.tls, r.db); o >= 0 {
				offset = int64(start) + int64(o)
			}
			return r.errmsg(), offset
		}
		stmt := *(*uintptr)(cmem(pstmt))
		next := *(*uintptr)(cmem(ptail))
		if stmt != 0 {
			msg, offset := f(stmt, start)
			sqlite3.Xsqlite3_finalize(r.tls, stmt)
			if msg != "" {
				return msg, int64(offset)
			}
		}
		if next <= cur {
			break
		}
		cur = next
	}
	return "", -1
}

// execAll runs every statement of text.
func (r *rawDB) execAll(text string) (string, int64) {
	return r.prepareEach(text, func(stmt uintptr, start int) (string, int) {
		for {
			switch rc := sqlite3.Xsqlite3_step(r.tls, stmt); rc {
			case sqlite3.SQLITE_ROW:
				continue
			case sqlite3.SQLITE_DONE:
				return "", 0
			default:
				return r.errmsg(), start
			}
		}
	})
}

// query runs one statement and answers its rows as text.
func (r *rawDB) query(text string) [][]string {
	var out [][]string
	r.prepareEach(text, func(stmt uintptr, _ int) (string, int) {
		n := int(sqlite3.Xsqlite3_column_count(r.tls, stmt))
		for sqlite3.Xsqlite3_step(r.tls, stmt) == sqlite3.SQLITE_ROW {
			row := make([]string, n)
			for i := range n {
				row[i] = libc.GoString(sqlite3.Xsqlite3_column_text(r.tls, stmt, int32(i)))
			}
			out = append(out, row)
		}
		return "", 0
	})
	return out
}

func quoteText(s string) string {
	return "'" + strings.ReplaceAll(s, "'", "''") + "'"
}

func (r *rawDB) tables() []Table {
	var out []Table
	for _, row := range r.query("SELECT name, sql FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name") {
		t := Table{Name: row[0], Sql: row[1], Columns: []TableColumn{}}
		for _, c := range r.query("SELECT name, type, \"notnull\", pk, dflt_value IS NOT NULL FROM pragma_table_info(" + quoteText(t.Name) + ") ORDER BY cid") {
			t.Columns = append(t.Columns, TableColumn{
				Name:       c[0],
				Declared:   c[1],
				NotNull:    c[2] == "1",
				PrimaryKey: c[3] != "0",
				HasDefault: c[4] == "1",
			})
		}
		out = append(out, t)
	}
	return out
}

// describe prepares one statement and reads its columns and plan.
func (r *rawDB) describe(text string) Statement {
	s := Statement{Columns: []Column{}, Plan: []string{}, Offset: -1}
	described := false
	msg, offset := r.prepareEach(text, func(stmt uintptr, _ int) (string, int) {
		if described {
			return "a query is one statement; this one has more after it", 0
		}
		described = true
		s.Params = int64(sqlite3.Xsqlite3_bind_parameter_count(r.tls, stmt))
		n := int(sqlite3.Xsqlite3_column_count(r.tls, stmt))
		for i := range n {
			c := Column{
				Name:     libc.GoString(sqlite3.Xsqlite3_column_name(r.tls, stmt, int32(i))),
				Declared: libc.GoString(sqlite3.Xsqlite3_column_decltype(r.tls, stmt, int32(i))),
				Table:    libc.GoString(sqlite3.Xsqlite3_column_table_name(r.tls, stmt, int32(i))),
				Origin:   libc.GoString(sqlite3.Xsqlite3_column_origin_name(r.tls, stmt, int32(i))),
			}
			if c.Table != "" && c.Origin != "" {
				c.NotNull = r.notNull(c.Table, c.Origin)
			}
			s.Columns = append(s.Columns, c)
		}
		return "", 0
	})
	if msg != "" {
		s.Error, s.Offset = msg, offset
		return s
	}
	for _, row := range r.query("EXPLAIN QUERY PLAN " + text) {
		if len(row) == 4 {
			s.Plan = append(s.Plan, row[3])
		}
	}
	return s
}

// notNull reports whether table.column is declared NOT NULL, or is an
// INTEGER PRIMARY KEY, which is the rowid and never NULL.
func (r *rawDB) notNull(table, column string) bool {
	ctable, _ := libc.CString(table)
	defer libc.Xfree(r.tls, ctable)
	ccolumn, _ := libc.CString(column)
	defer libc.Xfree(r.tls, ccolumn)
	out := libc.Xmalloc(r.tls, 8*5)
	defer libc.Xfree(r.tls, out)
	notNull := out + 16
	primary := out + 20
	rc := sqlite3.Xsqlite3_table_column_metadata(r.tls, r.db, 0, ctable, ccolumn, out, out+8, notNull, primary, out+24)
	if rc != sqlite3.SQLITE_OK {
		return false
	}
	if *(*int32)(cmem(notNull)) != 0 {
		return true
	}
	declared := libc.GoString(*(*uintptr)(cmem(out)))
	return *(*int32)(cmem(primary)) != 0 && strings.EqualFold(declared, "INTEGER")
}

// cmem is the C memory libc allocated at p, which the Go heap does not
// manage, so the address stays valid as long as libc keeps it.
func cmem(p uintptr) unsafe.Pointer {
	return unsafe.Add(nil, p)
}
