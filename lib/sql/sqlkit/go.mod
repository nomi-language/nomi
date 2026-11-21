module github.com/nomi-language/nomi/lib/sql/sqlkit

go 1.27.0

require (
	github.com/nomi-language/nomi/lib/sql/migrate v0.0.0-20261102000000-000000000000
	github.com/nomi-language/nomi/lib/sql/postgres v0.0.0-20261102000000-000000000000
	github.com/nomi-language/nomi/lib/sql/sqlite v0.0.0-20261026231947-3434642c92e9
)

replace github.com/nomi-language/nomi/lib/sql/migrate => ../migrate

replace github.com/nomi-language/nomi/lib/sql/postgres => ../postgres

replace github.com/nomi-language/nomi/lib/sql/sqlite => ../sqlite
