package rt

import "reflect"

// The names of std's `host type`s whose values are rt's own Go structs
// (std/io's Reader, std/http_host's Client, ...). Such a type declares no
// `impl Debug`, so its Debug is the universal default, the bare type name
// (spec §12 *Display and Debug*), at the top and nested; its Display, which a values:
// row reads, is `<Name>`, as a HostHandle's is. Dynamic, Context and
// Supervisor are absent: Dynamic's Debug is std's impl, and the other two
// render as their Opaque text.
//
// internal/irbuild's TestStdHostTypesRenderByName holds this table to
// irbuild's stdHostSpecs: every row there whose Go type is an rt struct
// with no Debug of its own is named here, by the same name.
var hostTypeNames = map[reflect.Type]string{
	reflect.TypeFor[Reader]():         "Reader",
	reflect.TypeFor[Writer]():         "Writer",
	reflect.TypeFor[File]():           "File",
	reflect.TypeFor[FileSystem]():     "FileSystem",
	reflect.TypeFor[ChildProcess]():   "Child",
	reflect.TypeFor[ProcessFake]():    "Fake",
	reflect.TypeFor[HTTPClient]():     "Client",
	reflect.TypeFor[HTTPExchange]():   "Exchange",
	reflect.TypeFor[HTTPListener]():   "Listener",
	reflect.TypeFor[HTTPIncoming]():   "Incoming",
	reflect.TypeFor[TLSCertificate](): "Certificate",
	reflect.TypeFor[TLSConfig]():      "TlsConfig",
	reflect.TypeFor[NetConn]():        "Conn",
	reflect.TypeFor[NetListener]():    "TcpListener",
	reflect.TypeFor[HTTPMux]():        "Mux",
	reflect.TypeFor[HTTPJar]():        "Jar",
	reflect.TypeFor[HTTPHandle]():     "Handle",
	reflect.TypeFor[CsvRecords]():     "Records",
	reflect.TypeFor[XmlTokens]():      "Tokens",
	reflect.TypeFor[Regex]():          "Regex",
	reflect.TypeFor[BoolTrue]():       "True",
	reflect.TypeFor[BoolFalse]():      "False",
}

// HostTypeName is the std type name of v when v is one of hostTypeNames'
// rt structs.
func HostTypeName(v any) (string, bool) {
	if v == nil {
		return "", false
	}
	name, ok := hostTypeNames[reflect.TypeOf(v)]
	return name, ok
}
