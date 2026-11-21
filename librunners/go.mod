module github.com/nomi-language/nomi/librunners

go 1.27.0

require (
	github.com/nomi-language/nomi v0.0.0-00010101000000-000000000000
	github.com/nomi-language/nomi/lib/image v0.0.0-00010101000000-000000000000
)

require (
	github.com/BurntSushi/toml v1.6.0 // indirect
	github.com/iancoleman/strcase v0.3.0 // indirect
	github.com/rivo/uniseg v0.4.7 // indirect
	github.com/tetratelabs/wazero v1.12.0 // indirect
	golang.org/x/crypto v0.51.0 // indirect
	golang.org/x/image v0.31.0 // indirect
	golang.org/x/mod v0.36.0 // indirect
	golang.org/x/sys v0.44.0 // indirect
	golang.org/x/text v0.37.0 // indirect
)

replace (
	github.com/nomi-language/nomi => ../
	github.com/nomi-language/nomi/lib/image => ../lib/image
)
