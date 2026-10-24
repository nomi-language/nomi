---
title: "Databases"
description: "Write SQL against a schema the compiler knows, get typed Nomi functions for it, run them in transactions, and test them on a fresh database."
---

This chapter shows how a Nomi program reads and writes a SQL database. It
follows a small shop that keeps users and their orders, and covers:

- the schema, written as SQL migrations;
- the snapshot, which lets the compiler check SQL without a database;
- `sqlkit.query!` declarations, which turn SQL into typed functions;
- columns that may hold no value, joins and totals;
- parameters, and why a value can never become SQL;
- transactions;
- the errors the editor shows for a wrong query;
- tests that each get a fresh database;
- `std/sql`, the types every database library shares.

Two modules do the work. `sqlite` is the driver, the code that talks to
SQLite. SQLite is a database that lives in one file, or in memory, with no
server to run. `sqlkit` checks your SQL and writes Nomi functions for it.
`nomi add github.com/nomi-language/sql/sqlkit` and
`nomi add github.com/nomi-language/sql/sqlite` will add them to a project
once the modules are published.

The driver calls Go code, as the [FFI](/ffi-and-dynamic/) chapter describes,
so a program that uses it can't run in the browser. The blocks you can run
here use only `std/sql`. The output under the other blocks comes from running
the shop, which is the `examples/shop` directory beside the two modules.

## The schema

A database keeps its data in tables. A table has named columns, and each row
of the table has a value for each column. The **schema** is the list of
tables and their columns.

You write the schema as **migrations**. A migration is a SQL file that
changes the schema: it creates a table, or adds a column to one. The
migrations apply in the order of their file names, so each name starts with
the date and time it was written. The shop has two, in `db/migrations/`.
The first, `20261019120000_users_and_orders.sql`, creates both tables:

```sql
CREATE TABLE users (
    id          INTEGER PRIMARY KEY,
    email       TEXT NOT NULL UNIQUE,
    name        TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE orders (
    id          INTEGER PRIMARY KEY,
    user_id     INTEGER NOT NULL REFERENCES users (id),
    status      TEXT NOT NULL DEFAULT 'pending'
                CHECK (status IN ('pending', 'paid', 'shipped', 'cancelled')),
    -- SQLite keeps a DECIMAL as a 64-bit float, exact to 15 digits.
    total       DECIMAL(12, 2) NOT NULL,
    placed_at   TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);
```

The second, `20261102090000_orders_shipped_on.sql`, came later and adds a
column:

```sql
ALTER TABLE orders ADD COLUMN shipped_on DATE;
```

SQL marks a missing value with `NULL`. A column declared `NOT NULL` always
has a value. A column without it is **nullable**: a row may hold `NULL`
there. In the shop, a user's `name` and an order's `shipped_on` are
nullable.

The other words are rules the database enforces:

- `PRIMARY KEY` makes `id` the number that names each row. SQLite fills it
  in.
- `UNIQUE` means no two users share an email.
- `REFERENCES users (id)` means each order's `user_id` must be some user's
  `id`.
- The `CHECK` line allows only four values in `status`.

sqlkit looks for the migrations in `db/migrations/`. The shop keeps them
there, so its `nomi.toml` says nothing about its database. A project that
keeps them elsewhere says where in a table named after the database:

```toml
# nomi.toml
[sqlkit.database.main]
migrations = "sql/migrations"
snapshot = "sql/main.snapshot.json"
```

`main` is the database's name. Every key may be left out, and so may the
table, when the project has one database. The snapshot comes in the next
section.

A module can add kinds of declaration of its own to the language, and
sqlkit adds two: `database` and `query`. Each is a **macro**: code in the
library that writes the declaration's Nomi code while your program is
checked. The `!` after the name marks a macro, so you can tell a library
writes the code. The [Macros](/macros/) chapter says how they work.

You reach a macro through the file that declares it, as you call a
function of a file. The shop's `schema.nomi` imports sqlkit and declares the
database:

```nomi
import sqlkit

/// The shop's SQLite database.
pub sqlkit.database! main
```

From the schema, `sqlkit.database! main` writes Nomi code for you:

- a struct for each table, with a field for each column, named after one
  of its rows: the table `users` holds `User` rows;
- an enum for each column that a `CHECK (column IN (...))` limits;
- `migrations`, the migration files as a list, which tests use to build a
  database.

`nomi expand schema.nomi` prints that code. Here is the start of it:

```nomi
// sqlkit.database! main (line 7), expanded by the macro database of module sqlkit
import {
    std/calendar
    std/instant
    std/sql
    sqlkit
    sqlkit/runtime
}

/// A row of the table `orders`.
pub struct Order {
    id: Int
    user_id: Int
    status: OrderStatus
    total: Decimal
    placed_at: instant.Instant
    shipped_on: Maybe<calendar.Date>
}

/// A row of the table `users`.
pub struct User {
    id: Int
    email: String
    name: Maybe<String>
    created_at: instant.Instant
}

/// The values `CHECK (status IN (...))` allows in `orders.status`.
pub enum OrderStatus {
    Pending
    Paid
    Shipped
    Cancelled
}
```

The rest is the code that reads and writes `OrderStatus` as text, and
`migrations`.

A struct's name is its table's name in the singular: sqlkit turns a final
`ies` into `y` (`categories` holds `Category` rows), a final `ses` into `s`
(`addresses`, `Address`), and drops any other final `s` but one of `ss`. A
table the rule gets wrong names its rows in `nomi.toml`:

```toml
[sqlkit.database.main.tables]
people = "Person"
```

An enum takes its name from the row and the column, so `people.status`
would be `PersonStatus`.

Each column's SQL type picks its field's Nomi type:

- `INTEGER` is `Int`, and `TEXT` is `String`.
- `DECIMAL(12, 2)` is a `Decimal` with 2 digits after the point, so
  `12.50` reads back as `12.50d`. The [decimals](#decimals) section says
  more.
- `DATE` is a calendar `Date`, and `TIMESTAMPTZ`, a moment in time, is an
  `Instant`.
- A nullable column is a `Maybe`: `None` is `NULL`.
- The `status` column is the `OrderStatus` enum, not a `String`.

The sqlkit module's README lists every SQL type it reads.

## The snapshot

The compiler never connects to a database. `nomi check`, `nomi test` and
the editor all check your SQL, on your machine and on build servers, and
none of them should need a running database or its password. So sqlkit
describes the database once, ahead of time, and writes what it learns to a
file: the **snapshot**. The compiler reads only that file.

`nomi tool <module> <name>` runs a tool that a module ships. sqlkit's
`prepare` tool writes the snapshot:

```console
$ nomi tool sqlkit prepare
wrote db/main.snapshot.json: 2 tables, 9 queries (0 SQLite rejects)
```

It does three things:

- It applies the migrations to a new, empty SQLite database in memory.
- It finds every `sqlkit.query!` declaration in the module and asks SQLite to
  describe it: the columns it returns, their types, and whether each may
  be `NULL`. A query SQLite refuses is recorded with SQLite's error.
- It writes the tables and the queries to `db/main.snapshot.json`.

The snapshot is JSON. Its entries are always in the same order, so when the
schema or a query changes, the change shows as a small diff in review. Here
is one query's entry:

```json
{
  "file": "queries.nomi",
  "name": "user_by_email",
  "sql": "SELECT id, email, name, created_at FROM users WHERE email = ?1",
  "params": 1,
  "columns": [
    {"name": "id", "type_name": "INTEGER", "table": "users", "column": "id", "nullable": false},
    {"name": "email", "type_name": "TEXT", "table": "users", "column": "email", "nullable": false},
    {"name": "name", "type_name": "TEXT", "table": "users", "column": "name", "nullable": true},
    {"name": "created_at", "type_name": "TIMESTAMPTZ", "table": "users", "column": "created_at", "nullable": false}
  ],
  "error": null
}
```

The `?1` in its SQL marks where the query's first parameter goes; a second
would be `?2`, numbered in the order they appear. This chapter writes a
parameter that way wherever it shows the SQL a statement sends: in the
snapshot, in a printed statement and in a test's log.

Commit the snapshot with your code. Run `prepare` again after you change a
migration or a query. The snapshot also records a checksum of the
migrations it was made from, so a migration you add or change without
running `prepare` is an error at the `sqlkit.database!` declaration:

```console
error: db/main.snapshot.json is out of date: the migrations changed after the last `nomi tool sqlkit prepare`
 --> schema.nomi:7:12
  |
7 | pub sqlkit.database! main
  |            ^^^^^^^^^
  = help: run `nomi tool sqlkit prepare` to describe the migrations again
```

In an automated check, add `--check`: it writes nothing, and fails when the
snapshot is not what `prepare` would write:

```console
$ nomi tool sqlkit prepare --check
db/main.snapshot.json is out of date
error: db/main.snapshot.json would change: run `nomi tool sqlkit prepare`
```

The first run of `prepare` takes longer, because it builds the tool's Go
code, the SQLite driver included.

## Queries

A `sqlkit.query!` declaration is SQL with a Nomi name and signature. The
shop's queries are in `queries.nomi`:

```nomi
import {
    std/instant.Instant
    schema.{Order, OrderStatus, User}
    sqlkit
}

/// The user with this email, if any.
pub sqlkit.query! user_by_email(email: String) -> Maybe<User> Sql`
        SELECT id, email, name, created_at
        FROM users
        WHERE email = @email
    `
```

The declaration has three parts:

- a name and parameters, `user_by_email(email: String)`, as a function has;
- a result type, `-> Maybe<User>`: at most one row, read as a `User`;
- the SQL, between backticks. `@email` marks where the parameter goes.

The `Sql` right before the opening backtick is a tag. It says the text is
SQL, so the editor highlights it as SQL. sqlkit requires it, and a query
without it is an error:

```console
error: a query's body is SQL, tagged `Sql`
 --> queries.nomi:9:9
  |
9 |         SELECT id, email, name, created_at
  |         ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  = help: write `Sql` right before the opening backtick: ``Sql`SELECT ...` ``
```

`nomi expand queries.nomi` prints the function that each query becomes.
This is `user_by_email`'s:

```nomi
// sqlkit.query! user_by_email (line 8), expanded by the macro query of module sqlkit
import {
    std/sql
    sqlkit
    sqlkit/runtime
}

/// The user with this email, if any.
pub fn user_by_email(conn: sql.Conn, email: String) -> Result<Maybe<User>, sql.Error> {
    statement = runtime.statement(
        ["SELECT id, email, name, created_at FROM users WHERE email = ", ""],
        [runtime.bind(email)],
    )

    runtime.optional(conn, "user_by_email", statement, fn row -> Ok(#User{
            id: try runtime.int("user_by_email", row, 0),
            email: try runtime.text("user_by_email", row, 1),
            name: try runtime.text_null("user_by_email", row, 2),
            created_at: try runtime.timestamptz("user_by_email", row, 3),
        }))
}
```

Every query function takes a `sql.Conn` as its first argument, the
connection it runs on, and returns `Result<T, sql.Error>`, where `T` is the
result type the declaration writes. The answer is a `Result` because talking
to a database can fail. The one exception is `-> Rows<T>`, below, whose
`Result` comes when its rows are read. The [last section](#stdsql) covers
`Conn`.

The function also shows:

- The SQL is kept apart from `email`. The [parameters](#parameters) section
  says why.
- Each column is read into its field by a reader for the column's type:
  `int`, `text`, `text_null` for a nullable text column.

You call it like any function:

```nomi
Some(user) = try queries.user_by_email(db, "ada@example.com") else {
    None -> return Ok(Unit)
}
```

The result type says how many rows to expect:

- `-> T`: exactly one row. No rows, or more than one, is an error.
- `-> Maybe<T>`: at most one row. No rows is `None`, and more than one is an
  error.
- `-> List<T>`: every row.
- `-> Rows<T>`: every row, read one at a time with `Rows.fold`, so the rows
  are never all in memory at once.
- No result type: a list of anonymous structs, one field per column.

SQL that returns no rows, such as an `UPDATE` without `RETURNING`, has one
of two result types:

- `-> Changed`: the number of rows it changed, as sqlkit's struct
  `#Changed{rows: Int}`.
- `-> Unit`: nothing, for a statement whose count you do not need.

`T` is a struct whose fields are the columns, matched by name. A query that
returns one column can read it as a plain type instead. `RETURNING id` makes
an `INSERT` return the new row's id:

```nomi
/// Add a user, answering its id.
pub sqlkit.query! insert_user(email: String, name: Maybe<String>) -> Int Sql`
        INSERT INTO users (email, name) VALUES (@email, @name)
        RETURNING id
    `

/// Change an order's status: the number of orders changed.
pub sqlkit.query! set_status(id: Int, status: OrderStatus) -> Changed Sql`
        UPDATE orders SET status = @status WHERE id = @id
    `
```

`insert_user` answers `Result<Int, sql.Error>`. Passing `None` for `name`
stores `NULL`. `set_status` takes an `OrderStatus`, so only the four
allowed values can reach the column. Its SQL returns no rows, so it answers
`Result<sqlkit.Changed, sql.Error>`, and `.rows` is the number of orders it
changed. A caller that does not need the count discards it:
`_ = try queries.set_status(db, id, .Paid)`.

The count is a type of its own so that it can't be mistaken for a column.
If someone deletes the `RETURNING id` line, `insert_user` no longer returns
a row, and its `-> Int` would otherwise quietly become the number of rows
inserted, always 1. Instead it is an error:

```console
error: `insert_user` returns no rows, so it cannot answer an `Int`; write `-> Changed` for the number of rows it changed, or `-> Unit`
  --> queries.nomi:15:70
   |
15 | pub sqlkit.query! insert_user(email: String, name: Maybe<String>) -> Int Sql`
   |                                                                      ^^^
```

The snapshot records whether each statement returns rows, so sqlkit also
knows when the result type is missing:

```console
error: `set_status` returns no rows, so its result is the number of rows it changed: write `-> Changed`
  --> queries.nomi:27:19
   |
27 | pub sqlkit.query! set_status(id: Int, status: OrderStatus) Sql`
   |                   ^^^^^^^^^^
   = help: write `-> Changed` for the count, or `-> Unit` to ignore it
```

## Joins, NULL and totals

A **join** combines rows of two tables that match. `orders_for_user` pairs
each of a user's orders with the user's row, to add the email:

```nomi
/// A user's orders, newest first, each with the user's email.
pub sqlkit.query! orders_for_user(user_id: Int, limit: Int) Sql`
        SELECT o.id, o.status, o.total, o.placed_at, u.email
        FROM orders o
        JOIN users u ON u.id = o.user_id
        WHERE o.user_id = @user_id
        ORDER BY o.placed_at DESC, o.id DESC
        LIMIT @limit
    `
```

`orders o` lets the query call the table `o`. The query has no result type,
so it answers a list of anonymous structs. Each has the fields `id`, `status`,
`total`, `placed_at` and `email`, and `status` is an `OrderStatus`.

A plain `JOIN` leaves out a user with no orders. A `LEFT JOIN` keeps every
user, and fills the order's columns with `NULL` for a user who has none.
`count(o.id)` is an **aggregate**: a function that combines many rows into
one value. `GROUP BY u.id` makes one row per user, so the count is that
user's orders:

```nomi
/// Every user with the number of orders they placed, including those who
/// placed none.
pub sqlkit.query! order_counts() Sql`
        SELECT u.email, o.id AS last_order, count(o.id) AS "orders!: Int"
        FROM users u
        LEFT JOIN orders o ON o.user_id = u.id
        GROUP BY u.id
        ORDER BY u.email
    `
```

`orders.id` is never `NULL` in its table, but after a `LEFT JOIN` it can be.
`prepare` asks SQLite which tables a join may leave out, so `last_order` is a
`Maybe<Int>`.

A column computed by an expression, such as `count(o.id)`, has no SQL type,
and sqlkit can't tell whether it is ever `NULL`. You say so in the column's
name, after `AS`, inside double quotes:

- `AS "n!"`: the column is never `NULL`, so it is not a `Maybe`.
- `AS "n?"`: the column may be `NULL`, so it is a `Maybe`.
- `AS "n: Int"`: the column's Nomi type. A struct field gives the type when
  there is one; an anonymous struct needs this.

`"orders!: Int"` uses `!` and a type. sqlkit takes the marks out before the SQL is
sent, so the column is called `orders`. The function `order_counts` answers
this type:

```text
Result<List<#{email: String, last_order: Maybe<Int>, orders: Int}>, sql.Error>
```

A struct of your own can hold the rows too. Its fields give the types, so
the count needs only `!`:

```nomi
/// Revenue per customer from paid and shipped orders since a moment. SQLite
/// declares no type for a sum; the `CAST` declares it DECIMAL(12, 2), so it
/// reads back at scale 2.
pub sqlkit.query! revenue_since(since: Instant) -> List<CustomerRevenue> Sql`
        SELECT u.id AS user_id, u.email,
               count(*) AS "order_count!",
               CAST(sum(o.total) AS DECIMAL(12, 2)) AS "revenue!"
        FROM users u
        JOIN orders o ON o.user_id = u.id
        WHERE o.status IN ('paid', 'shipped') AND o.placed_at >= @since
        GROUP BY u.id, u.email
        ORDER BY revenue DESC
    `

/// A customer's revenue.
pub struct CustomerRevenue {
    user_id: Int
    email: String
    order_count: Int
    revenue: Decimal
}
```

The sum has a `CAST` because SQLite has no exact decimal arithmetic. It adds
the totals as floating-point numbers, and doesn't say what type the result
is. `CAST(... AS DECIMAL(12, 2))` says the result has 2 digits after the
point, so `revenue` reads back as `12.50d`, not `12.5d`. If floating-point
error has crept into a sum, so that it is not exactly a number with 2
decimals, reading it is an error. The value is never rounded for you.

## Parameters

`@email` and `@since` are SQL's own named parameters. A parameter never
becomes SQL text. The SQL goes to the database with a placeholder where each
parameter goes, and the values travel separately, so the database never
reads a value as SQL. Each `@name` is sent as the next numbered
placeholder, as the snapshot shows.

This rules out **SQL injection**, where text a user typed changes what a
query does. If someone signs up with the email `x' OR '1'='1`, the query
looks for a user with that exact email and finds none.

`std/sql` has a typed literal, `Sql"..."`, for writing a statement by hand.
Its `${...}` slots work the same way:

```nomi-run
import std/sql.Sql

fn main() {
    email = "x' OR '1'='1"
    statement = Sql"SELECT id, name FROM users WHERE email = ${email}"

    dbg statement.parts
    dbg statement.params
    dbg "${statement}"
    Unit
}

```
<!-- expect
dbg line 7: statement.parts = ["SELECT id, name FROM users WHERE email = ", ""]
dbg line 8: statement.params = [Text("x' OR '1'='1")]
dbg line 9: "${statement}" = "SELECT id, name FROM users WHERE email = ?1"
-->

A statement holds the SQL around the slots in `parts`, and the values in
`params`. The last part is the text after the last slot, empty here. The
email stays a `Text` value, quotes and all. Printing the statement writes
`?1` where the value goes. A driver writes its own database's placeholders
between the parts. The [Typed Literals](/typed-literals/) chapter explains
how a literal like this is built.

In a query, an `@` followed by a letter or `_` starts a parameter's name,
which goes on with letters, digits and `_`. Any other `@` is SQL, such as
Postgres's `@>` operator. So is an `@` inside a string such as
`'ada@example.com'`, a quoted name or a comment.

A query's SQL is a raw string, the kind between backticks, and Nomi does not
interpolate `${...}` in a raw string. A `${email}` there would reach the
database as text, so sqlkit refuses it:

```console
error: a query body is raw SQL, so `${...}` is not interpolated
  --> queries.nomi:11:23
   |
11 |         WHERE email = ${email}
   |                       ^^^^^^^^
   = help: write `@email`: a query binds a parameter with SQL's `@name`
```

sqlkit checks the parameters of a query:

- Every `@name` must name a parameter.
- Every parameter must be used.

A misspelled name is an error at the name:

```console
error: `mail` is not a parameter of `user_by_email`
  --> queries.nomi:11:23
   |
11 |         WHERE email = @mail
   |                       ^^^^^
   = help: its parameters are `email`
```

## Transactions

A **transaction** groups statements so that either all of them take effect
or none does. Signing up with a first order is two inserts. If the order
fails, the user should not be registered either:

```nomi
/// Register a user and place their first order, in one transaction: if
/// the order fails, the user is not registered either.
pub fn sign_up_with_order(conn: Conn, email: String, total: Decimal) -> Result<Int, Error> {
    sql.transaction(conn, fn tx -> {
        user_id = try queries.insert_user(tx, email, None)
        queries.insert_order(tx, user_id, total)
    })
}
```

`sql.transaction` starts a transaction and runs the function with it, as
`tx`:

- When the function returns `Ok`, it commits: the changes take effect.
- When it returns `Err`, or breaks with something like a division by zero,
  it rolls back: every change made through `tx` is undone.

A query function takes any `Conn`, so the same `insert_user` runs on the
connection or, as here, on the transaction. `sql.transaction` on a `Conn`
that is already a transaction starts a savepoint inside it, so a failure
inside undoes only the inner part.

You can watch this in the browser with `std/sqltest`'s `Fake`, a `Conn` for
tests that runs no SQL. It records everything it is sent, and answers each
statement with a function you give it. This one refuses a negative total,
as a `CHECK` on the column would:

```nomi-run
import {
    std/io
    std/sql.{self, Conn, ConstraintKind, Sql}
    std/sqltest.Fake
}

/// Register a user and place their first order, in one transaction.
fn sign_up(conn: Conn, email: String, total: Decimal) -> Result<Unit, sql.Error> {
    sql.transaction(conn, fn tx -> {
        _ = try Conn.exec(tx, Sql"INSERT INTO users (email) VALUES (${email})")
        _ = try Conn.exec(tx, Sql"INSERT INTO orders (total) VALUES (${total})")
        Ok(Unit)
    })
}

// Refuses a negative total, as a CHECK on the column would.
fn refuse_negative(params: List<sql.Value>) -> Result<Unit, sql.Error> {
    negative = Iter.any?(params, fn p -> {
        case p {
            .Decimal(d) -> d < 0d
            _ -> False
        }
    })

    if negative {
        Err(#sql.Error.Constraint{
            kind: ConstraintKind.Check,
            name: "total_not_negative",
            table: Some("orders"),
            column: None,
        })
    } else {
        Ok(Unit)
    }
}

fn main() {
    db = Fake.new(
        answer: fn statement, _ -> {
            try refuse_negative(statement.params)
            Ok([])
        }
    )

    case sign_up(db, "ada@example.com", -5d) {
        Ok(_) -> io.print("signed up")
        Err(e) -> io.print("refused: ${e}")
    }

    _ = sign_up(db, "grace@example.com", 12.50d)

    Iter.each(Fake.log(db), io.print)
    io.print("in effect: ${Iter.count(Fake.committed(db))} statements")
}

```
<!-- expect
refused: check constraint `total_not_negative` on table `orders` failed
BEGIN
INSERT INTO users (email) VALUES (?1)
INSERT INTO orders (total) VALUES (?1)
ROLLBACK
BEGIN
INSERT INTO users (email) VALUES (?1)
INSERT INTO orders (total) VALUES (?1)
COMMIT
in effect: 2 statements
-->

`Fake.log` lists everything the fake was sent, and `Fake.committed` the
statements that took effect. Ada's order fails, so her transaction rolls
back and her user row goes with it. Grace's commits. Of the four inserts
sent, only Grace's two took effect.

## Running the shop

The shop's `main.nomi` builds a database in memory, places some orders and
reads them back:

```nomi
fn main() -> Result<Unit, Error> {
    sql.with_connection(sqlite.memory, fn db -> {
        try sqlkit.migrate(db, schema.migrations)
        ada = try shop.sign_up_with_order(db, "ada@example.com", 12.50d)
        _ = try queries.insert_user(db, "grace@example.com", Some("Grace"))

        Some(user) = try queries.user_by_email(db, "ada@example.com") else {
            None -> return Ok(Unit)
        }

        _ = try shop.place_paid_order(db, user.id, 30d)
        io.print("${user.email} placed order ${ada}")

        orders = try queries.orders_for_user(db, user.id, 10)

        Iter.each(orders, fn o -> {
            io.print("order ${o.id}: ${o.status}, ${o.total}, for ${o.email}")
        })

        counts = try queries.order_counts(db)
        Iter.each(counts, fn c -> io.print("${c.email}: ${c.orders} orders"))

        revenue = try queries.revenue_since(db, Instant.from_seconds(0))

        Iter.each(revenue, fn r -> {
            io.print("${r.email}: ${r.order_count} paid orders, ${r.revenue}")
        })

        total = try shop.total_of_all_orders(db)
        io.print("every order: ${total}")
        Ok(Unit)
    })
}
```

```console
$ nomi run main.nomi
ada@example.com placed order 1
order 2: paid, 30.00, for ada@example.com
order 1: pending, 12.50, for ada@example.com
ada@example.com: 2 orders
grace@example.com: 0 orders
ada@example.com: 1 paid orders, 30.00
every order: 42.50
```

This shows a few more pieces:

- `sqlite.memory` opens a new database in memory. `sql.with_connection`
  opens it, runs the function on it, and closes it however the function
  ends.
- `sqlkit.migrate` runs the migrations the database has not run yet, in
  order, each in its own transaction. It records each one it runs in a
  table, `nomi_migrations`, with a checksum of its text, so it builds an
  empty database and brings one that lives in a file up to date, run after
  run. If a migration's text changed after it ran, `migrate` refuses to run
  anything and names the file: write the change as a new migration.
- `shop.place_paid_order` inserts an order and sets its status in one
  transaction. `shop.total_of_all_orders` folds `all_orders`, a
  `-> Rows<Order>` query, into a sum.

### Decimals

Every total prints with two decimals, because the `total` column is
`DECIMAL(12, 2)`. SQLite has no decimal type of its own. It stores a
`DECIMAL` as a 64-bit floating-point number, which holds any decimal of up
to 15 digits exactly. The driver keeps that promise:

- It reads a `DECIMAL(p, s)` column at `s` digits after the point:
  `12.5` comes back as `12.50d`, and `7` as `7.00d`.
- It refuses to store a `Decimal` of more than 15 digits, which SQLite would
  round. The error is a `sql.Error.Database` with the code
  `SQLITE_MISMATCH`.
- It refuses to read a value with more decimals than the column allows.

`prepare` warns about a `DECIMAL` column that can't keep this promise: one
declared with more than 15 digits, or with no scale:

```console
warning: db/migrations/20261201090000_discount.sql:1: `orders.discount` is DECIMAL with no scale, so a value reads back at its shortest scale (12.5, not 12.50): declare DECIMAL(p, s)
```

For amounts with more digits, or sums over many rows that must always
succeed, store whole cents in an `INTEGER` column. SQLite's integer
arithmetic is exact.

## Errors in the editor

The editor checks queries as you type, because checking needs only the
snapshot. It shows the same errors as `nomi check`, at the SQL they are
about. Say you misspell `email` in `user_by_email`:

```console
error: `user_by_email` is not in db/main.snapshot.json: its SQL changed after the last `nomi tool sqlkit prepare`
 --> queries.nomi:9:9
  |
9 |         SELECT id, emial, name, created_at
  |         ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ (through line 11)
  = help: run `nomi tool sqlkit prepare` to describe the queries again
```

The snapshot describes the old SQL, so the compiler can't check the new
SQL yet. The editor offers a quick fix for this error, "Describe the queries
with `nomi tool sqlkit prepare`". Choosing it runs `prepare`, and the editor
checks the file again. The editor never runs `prepare` on its own.

Now SQLite has described the query and refused it. Its error points at the
word:

```console
error: no such column: emial
 --> queries.nomi:9:20
  |
9 |         SELECT id, emial, name, created_at
  |                    ^^^^^
  = help: reported by SQLite when `nomi tool sqlkit prepare` described `user_by_email`
```

A field of the wrong type is an error at its column. Here a new query,
`contacts() -> List<Contact>`, reads `email` into a field `email: Int` of
its `Contact` struct:

```console
error: Int does not implement SqlText (required by `where T: SqlText`)
  --> queries.nomi:89:16
   |
89 |         SELECT email, name FROM users
   |                ^^^^^
   = help: `email` is TEXT, so the field should be `String`
   = help: write an `impl SqlText for Int` block
```

The first help is the fix. The second applies when the field's type is one
of your own that should be stored as text, such as an `Email` type; the
sqlkit module's README says how.

Reading the nullable `name` into a `String` field is an error too. Its help
says the field must be a `Maybe`, or the query must assert the column is
never `NULL` with `AS "name!"`.

Inside a query's SQL, the editor also helps you write it:

- Hovering over a table or a column shows its type and the migration line
  that created it.
- Go to definition on a table or a column opens that migration line.
- Completion offers the tables and their columns.

## Testing with a fresh database

Every test should start from a known state. The shop's tests use a test
group, whose `setup` runs before each test and hands it a value, as the
[Testing](/testing/#groups-and-setup) chapter explains. Here the value is a
fresh database:

```nomi
// Rolls a test's transaction back when the test ends.
fn roll_back(tx: Conn) {
    _ = Conn.rollback(tx)
}

group "the shop" {
    // Each test gets a fresh in-memory database with the schema the
    // migrations build, and runs inside a transaction rolled back when it
    // ends: the shape a test against a shared database takes, where the
    // rollback is what keeps the tests apart.
    setup {
        db = try sqlite.memory()
        defer sql.close_quietly(db)
        try sqlkit.migrate(db, schema.migrations)
        tx = try Conn.begin(db)
        defer roll_back(tx)
        tx
    }

    test "a second user with the same email breaks the unique constraint", db {
        _ = try queries.insert_user(db, "ada@example.com", None)

        assert queries.insert_user(db, "ada@example.com", None) == Err(
            #sql.Error.Constraint{
                kind: ConstraintKind.Unique,
                name: "users_email_key",
                table: Some("users"),
                column: Some("email"),
            }
        )
    }
}
```

For each test, `setup` does this:

- `sqlite.memory()` opens a new, empty database in memory.
- `sqlkit.migrate` builds the schema from the migrations.
- `Conn.begin` starts a transaction, and the test gets it as `db`.
- The two `defer` lines run when the test ends: the transaction rolls back,
  then the database closes.

An in-memory database already keeps each test's data apart. The transaction
shows the shape a test takes against a database that the tests share, where
rolling back is what keeps them apart.

The test shows what a broken rule looks like. The second `insert_user`
breaks the `UNIQUE` on `email`, so it answers a `sql.Error.Constraint` that
names the rule.

```console
$ nomi test .
ok shop_test.nomi :: the shop / a user reads back as its row
ok shop_test.nomi :: the shop / a second user with the same email breaks the unique constraint
ok shop_test.nomi :: the shop / an order reads back with its enum status and decimal total
ok shop_test.nomi :: the shop / a failed sign-up leaves nothing behind
ok shop_test.nomi :: the shop / a join reads every order of a user, newest first
ok shop_test.nomi :: the shop / an outer join's columns are Maybe, and an aggregate counts
ok shop_test.nomi :: the shop / revenue sums the paid orders of each customer
ok shop_test.nomi :: the shop / a total keeps its column's scale, and is exact to 15 digits
ok shop_test.nomi :: the shop / a sum of many small totals is exact
ok shop_test.nomi :: the shop / a status update answers the rows it changed
ok shop_test.nomi :: the shop / revenue since an hour ago counts an order placed now
test result: ok. 11 passed, 0 failed
```

## `std/sql`

[`std/sql`](/reference/sql/) holds the types that drivers and libraries such
as sqlkit share:

- `Conn` is a connection to a database, or a transaction on one. It is an
  interface: `query` reads rows, `exec` changes them, `begin`, `commit` and
  `rollback` handle transactions, and `close` closes the connection.
  `sqlite.open(path)` and `sqlite.memory()` each answer one.
- `Statement` is SQL and its parameters, written with `Sql"..."`.
- `Value` is one value as it goes to or comes from the database. `ToSql`
  and `FromSql` turn Nomi values into a `Value` and back.
- `Row` is one row of a result: its column names and values.
- `sql.Error` says why a statement failed.
- `sql.transaction` runs a function in a transaction, `sql.with_connection`
  opens and closes a connection around one, and `sql.close_quietly` closes a
  connection in a `defer`.

Without sqlkit, you send statements yourself and read each column by name
with `Row.get`. It answers an error when the value is not the type you ask
for:

```nomi-run
import std/sql.{Row, Value}

fn main() {
    row = Row.new("SELECT email, name FROM users", [
        #("email", Value.Text("ada@example.com")),
        #("name", Value.Null),
    ])

    dbg Row.get<String>(row, "email")
    dbg Row.get<Maybe<String>>(row, "name")
    dbg Row.get<String>(row, "name")
    dbg Row.get<Int>(row, "email")
    Unit
}

```
<!-- expect
dbg line 9: Row.get<String>(row, "email") = Ok("ada@example.com")
dbg line 10: Row.get<Maybe<String>>(row, "name") = Ok(None)
dbg line 11: Row.get<String>(row, "name") = Err(#UnexpectedNull{query: "SELECT email, name FROM users", column: "name"})
dbg line 12: Row.get<Int>(row, "email") = Err(#Decode{query: "SELECT email, name FROM users", column: "email", expected: "Int", found: "Text"})
-->

A driver builds each row with `Row.new`, as this example does by hand. Read
a nullable column as a `Maybe`, which gives `None` for `NULL`. Reading
`NULL` as a `String` is an `UnexpectedNull` error, and reading text as an
`Int` is a `Decode` error.

`sql.Error` has a variant for each way a statement fails. The one you
handle most is `Constraint`, for a statement the schema's rules refused. It
holds the kind of rule (`Unique`, `ForeignKey`, `NotNull`, `Check`) and its
name. The name is the same on SQLite and on Postgres. When the schema names
the rule, as `CONSTRAINT email_taken UNIQUE` or
`CREATE UNIQUE INDEX users_email_key ON users (email)` do, that is its name.
Otherwise it is the name Postgres gives a rule the schema leaves unnamed:
the shop's `UNIQUE` on `email` is `users_email_key`, the foreign key on
`orders.user_id` is `orders_user_id_fkey`, and the `CHECK` on `status` is
`orders_status_check`. A program can tell a taken email from other failures
by matching on the name.

A driver for another database implements the same `Conn`. Code written
against `Conn`, sqlkit's generated functions included, then works with it
unchanged. `std/sqltest` has the conformance suite, a set of tests that
checks a driver follows `Conn`'s rules for transactions, savepoints,
parameters and closing. The SQLite driver passes it.
