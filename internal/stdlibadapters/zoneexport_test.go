package stdlibadapters

import (
	"archive/zip"
	"bufio"
	"encoding/binary"
	"encoding/json"
	"go/build"
	"io"
	"maps"
	"math"
	"math/big"
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/rt"
)

// zoneArchive is the zone database of the Go toolchain, the one time/tzdata
// embeds.
func zoneArchive() string { return filepath.Join(build.Default.GOROOT, "lib/time/zoneinfo.zip") }

// zoneFiles is the TZif file of each name of zoneArchive.
func zoneFiles(t *testing.T) map[string][]byte {
	archive, err := zip.OpenReader(zoneArchive())
	if err != nil {
		t.Fatal(err)
	}
	defer archive.Close()
	files := map[string][]byte{}
	for _, entry := range archive.File {
		if strings.HasSuffix(entry.Name, "/") {
			continue
		}
		file, err := entry.Open()
		if err != nil {
			t.Fatal(err)
		}
		data, err := io.ReadAll(file)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := time.LoadLocationFromTZData(entry.Name, data); err != nil {
			t.Fatalf("%s: %v", entry.Name, err)
		}
		files[entry.Name] = data
	}
	return files
}

// TestZoneTables writes the zone database the Rust engine reads
// (rust/nomi-zones/src/zones.bin) to the file NOMI_ZONE_TABLES names, an
// absolute path. It holds every name of the database time/tzdata embeds.
//
// The file is the release's name in 8 octets, the rest of them 0, then how
// many names there are, then a row for each name in order: where the name
// begins in the file, its length, where its rules begin, and their length.
// The names follow, and then the rules, which names that are links of one
// zone share. Each number is 4 octets, big-endian. A zone's rules are the
// 64-bit part of its TZif file (RFC 8536) from the counts of its header, so
// without the 32-bit part, which Go does not read either.
func TestZoneTables(t *testing.T) {
	path := os.Getenv("NOMI_ZONE_TABLES")
	if path == "" {
		t.Skip("writes the Rust engine's zone database; set NOMI_ZONE_TABLES to the file to write")
	}
	script, err := os.ReadFile(filepath.Join(build.Default.GOROOT, "lib/time/update.bash"))
	if err != nil {
		t.Fatal(err)
	}
	release := regexp.MustCompile(`(?m)^DATA=(\w+)$`).FindSubmatch(script)
	if release == nil || len(release[1]) > 8 {
		t.Fatal("lib/time/update.bash names no release")
	}
	files := zoneFiles(t)
	names := slices.Sorted(maps.Keys(files))

	const header, row = 12, 16
	out := append(release[1], make([]byte, 8-len(release[1]))...)
	number := func(n int) { out = binary.BigEndian.AppendUint32(out, uint32(n)) }
	number(len(names))
	nameAt := header + row*len(names)
	rulesAt := nameAt + len(strings.Join(names, ""))
	var rules []byte
	at := map[string]int{}
	for _, name := range names {
		zone := string(zoneRules(t, name, files[name]))
		if _, written := at[zone]; !written {
			at[zone] = rulesAt + len(rules)
			rules = append(rules, zone...)
		}
		number(nameAt)
		number(len(name))
		number(at[zone])
		number(len(zone))
		nameAt += len(name)
	}
	out = append(append(out, strings.Join(names, "")...), rules...)
	if err := os.WriteFile(path, out, 0o644); err != nil {
		t.Fatal(err)
	}
	t.Logf("release %s: %d names of %d zones, %d octets", release[1], len(names), len(at), len(out))
}

// zoneRules is a TZif file from the counts of its 64-bit part.
func zoneRules(t *testing.T, name string, file []byte) []byte {
	const header, counts = 44, 20
	if len(file) < header || string(file[:4]) != "TZif" || file[4] < '2' {
		t.Fatalf("%s: no TZif file with a 64-bit part", name)
	}
	n := func(i int) int { return int(binary.BigEndian.Uint32(file[counts+4*i:])) }
	first := n(0) + n(1) + 8*n(2) + 5*n(3) + 6*n(4) + n(5)
	second := file[header+first:]
	if string(second[:4]) != "TZif" {
		t.Fatalf("%s: its 64-bit part is not where its header says", name)
	}
	return second[counts:]
}

// zoneDatabase is the zones of zoneArchive, as Go's time package loads them.
type zoneDatabase struct {
	files   map[string][]byte
	names   []string
	loaded  map[string]*time.Location
	machine map[string]bool // whether only the machine's database has a name
	leftOut int
}

// loadZones makes Go read the zones from zoneArchive, and requires that it
// does.
//
// Go looks for a zone in the machine's database before the one it embeds.
// ZONEINFO names the toolchain's copy of the embedded one, which comes before
// both. A name that only the machine's has, such as america/new_york where
// file names ignore case, still loads: onlyMachine reports one, and its cases
// are left out.
func loadZones(t *testing.T) *zoneDatabase {
	t.Setenv("ZONEINFO", zoneArchive())
	db := &zoneDatabase{files: zoneFiles(t), loaded: map[string]*time.Location{"UTC": time.UTC}, machine: map[string]bool{}}
	db.names = slices.Sorted(maps.Keys(db.files))
	for _, name := range db.names {
		if name == "UTC" {
			continue
		}
		got, err := time.LoadLocation(name)
		if err != nil {
			t.Fatal(err)
		}
		want, err := time.LoadLocationFromTZData(name, db.files[name])
		if err != nil {
			t.Fatal(err)
		}
		if !reflect.DeepEqual(got, want) {
			t.Fatalf("%s is not read from %s: run this test alone", name, zoneArchive())
		}
		db.loaded[name] = got
	}
	return db
}

func (db *zoneDatabase) onlyMachine(zone string) bool {
	if _, known := db.machine[zone]; !known {
		_, err := time.LoadLocation(zone)
		apart := zone == "" || zone == "Local" || zone == "UTC"
		db.machine[zone] = !apart && err == nil && db.files[zone] == nil
	}
	return db.machine[zone]
}

// distinct is one name of each zone.
func (db *zoneDatabase) distinct() []string {
	var names []string
	seen := map[string]bool{}
	for _, name := range db.names {
		if rules := string(db.files[name]); !seen[rules] {
			seen[rules] = true
			names = append(names, name)
		}
	}
	return names
}

// TestZoneExport writes what Go's time package answers of the zones that no
// host function does, for the Rust engine's to answer the same
// (rust/nomi-zones/tests/cases.rs). It runs only when NOMI_ZONE_EXPORT names
// the file to write, an absolute path. A line is one of TestHostExport's,
// which has the host functions over the zones.
//
// "time.lookup" is the abbreviation, the offset and the daylight saving flag
// of a zone at a second: of every name at a few moments and far ones, of
// every zone on both sides of each of its changes, and of zoneSample around
// the ends of the years 1900 to 2100. "time.names" is every name of the
// database.
func TestZoneExport(t *testing.T) {
	path := os.Getenv("NOMI_ZONE_EXPORT")
	if path == "" {
		t.Skip("writes the zones' clocks for the Rust engine; set NOMI_ZONE_EXPORT to the file to write")
	}
	db := loadZones(t)
	file, err := os.Create(path)
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	out := bufio.NewWriter(file)
	enc := json.NewEncoder(out)
	enc.SetEscapeHTML(false)
	cases := 0
	write := func(name string, args []string, want ...string) {
		line := hostLine{Name: name, Args: args, Want: "[" + strings.Join(want, ",") + "]"}
		if err := enc.Encode(line); err != nil {
			t.Fatal(err)
		}
		cases++
	}
	lookup := func(zone string, second int64) {
		at := time.Unix(second, 0).In(db.loaded[zone])
		name, offset := at.Zone()
		write("time.lookup", []string{hostText(t, zone), hostText(t, second)},
			hostText(t, name), hostText(t, int64(offset)), hostText(t, at.IsDST()))
	}

	var names []string
	for _, name := range db.names {
		names = append(names, hostText(t, name))
	}
	write("time.names", []string{}, names...)
	for _, name := range append([]string{"UTC"}, db.names...) {
		for _, second := range zoneMoments {
			lookup(name, second)
		}
	}
	for _, name := range db.distinct() {
		for _, change := range zoneChanges(db.loaded[name]) {
			lookup(name, change-1)
			lookup(name, change)
		}
	}
	for _, name := range zoneSample {
		for _, start := range yearStarts(db.loaded[name]) {
			lookup(name, start-1)
			lookup(name, start)
		}
	}
	if err := out.Flush(); err != nil {
		t.Fatal(err)
	}
	t.Logf("%d cases; check them with NOMI_ZONE_CASES=%s cargo test --manifest-path rust/Cargo.toml -p nomi-zones", cases, path)
}

// zoneExport makes the calls of the host functions that read a time zone's
// rules.
type zoneExport struct {
	*hostExport
	*zoneDatabase
	cases map[string][][]any
}

// zoneCases is the argument lists TestHostExport calls each function with
// that reads a time zone's rules: at the changes of zones, around readings a
// zone skips or shows twice, and with malformed names and texts.
func zoneCases(x *hostExport, db *zoneDatabase) map[string][][]any {
	z := &zoneExport{hostExport: x, zoneDatabase: db, cases: map[string][][]any{}}
	z.everyName()
	z.sampled()
	z.oddNames()
	z.texts()
	z.arithmetic()
	return z.cases
}

// call adds a call of a host function, unless what it answers for zone comes
// from the machine's database.
func (z *zoneExport) call(name, zone string, args ...any) {
	if z.onlyMachine(zone) {
		z.leftOut++
		return
	}
	z.cases[name] = append(z.cases[name], args)
}

// zonedAt is a DateTime, whose instant is an Int of any size.
func zonedAt(instant any, zone string) any {
	return rb.Struct("calendar.DateTime", "instant_nanos", instant, "zone", zone)
}

// nanosAt is a second and some nanoseconds as an instant.
func nanosAt(second, nanos int64) any {
	n := new(big.Int).Mul(big.NewInt(second), big.NewInt(int64(time.Second)))
	return rt.IntFromBig(n.Add(n, big.NewInt(nanos)))
}

// zoneFar is the seconds of moments far from any change: the ends of what Go
// holds, and of what fits in nanoseconds.
var zoneFar = []int64{
	math.MinInt64, math.MinInt64 + 1, math.MinInt64 + 86400, -1 << 62, -1 << 55, -9_223_372_037, -5_364_662_400,
	9_223_372_036, 9_223_372_037, 253_402_300_800, 1 << 40, 1 << 55, 1 << 62, math.MaxInt64 - 86400, math.MaxInt64 - 1, math.MaxInt64,
}

// zoneMoments is the seconds at which every name is read.
var zoneMoments = slices.Concat(zoneFar, []int64{-2_208_988_800, -631_152_000, -1, 0, 962_409_600, 1_767_225_600, 1_782_864_000, 4_118_083_200})

// zoneFields is the functions that answer a part of a DateTime.
var zoneFields = []string{
	"calendar.zoned_offset_nanos", "DateTime.to_string", "DateTime.to_offset", "DateTime.year", "DateTime.month", "DateTime.day",
	"DateTime.hour", "DateTime.minute", "DateTime.second", "DateTime.nanosecond",
}

// everyName calls with each name, at a few moments and far ones.
func (z *zoneExport) everyName() {
	for _, name := range append([]string{"UTC"}, z.names...) {
		z.call("calendar.zoned_from_instant_in_raw", name, z.instant(), name)
		z.call("calendar.zoned_with_zone_raw", name, zonedAt(z.instant(), z.names[z.rnd.Intn(len(z.names))]), name)
		z.call("calendar.zoned_in_zone_raw", name, z.naive(), name, int64(1+z.rnd.Intn(4)))
		for _, second := range zoneMoments {
			z.call("DateTime.to_string", name, zonedAt(nanosAt(second, 0), name))
		}
	}
}

// zoneChanges is when loc's clock changes, up to the year 2101, with the
// starts of years, which Go gives as the ends of a rule's year.
func zoneChanges(loc *time.Location) []int64 {
	var changes []int64
	last := time.Date(2101, 1, 1, 0, 0, 0, 0, time.UTC)
	for at := time.Unix(-1<<40, 0).In(loc); at.Before(last); {
		_, end := at.ZoneBounds()
		if end.IsZero() || !end.After(at) {
			break
		}
		changes = append(changes, end.Unix())
		at = end
	}
	return changes
}

// zoneSample is zones of every kind of rule: north and south of the equator,
// daylight saving in winter, offsets of a half hour and of a quarter, a gap
// and an overlap of a day, changes at midnight and past 24 hours, and none.
var zoneSample = []string{
	"UTC", "Etc/GMT+12", "Etc/GMT-14", "America/New_York", "America/St_Johns", "America/Sao_Paulo", "America/Caracas",
	"America/Santiago", "America/Nuuk", "America/Juneau", "America/Vancouver", "Europe/London", "Europe/Dublin", "Europe/Amsterdam",
	"Europe/Moscow", "Africa/Casablanca", "Africa/Cairo", "Africa/Monrovia", "Asia/Kathmandu", "Asia/Gaza", "Asia/Tehran", "Asia/Manila",
	"Asia/Pyongyang", "Australia/Lord_Howe", "Australia/Sydney", "Pacific/Apia", "Pacific/Kwajalein", "Pacific/Chatham", "Antarctica/Troll",
	"EST5EDT",
}

// yearStarts is when the years 1900 to 2100 begin at UTC and by loc's clock.
func yearStarts(loc *time.Location) []int64 {
	var starts []int64
	for year := 1900; year <= 2100; year++ {
		for _, in := range []*time.Location{time.UTC, loc} {
			starts = append(starts, time.Date(year, 1, 1, 0, 0, 0, 0, in).Unix())
		}
	}
	return starts
}

// sampled calls every function with zoneSample at its changes and around the
// ends of the years 1900 to 2100, and resolves the readings around each
// change under every mode.
func (z *zoneExport) sampled() {
	for _, name := range zoneSample {
		loc := z.loaded[name]
		for _, change := range zoneChanges(loc) {
			for _, at := range []any{nanosAt(change-1, 0), nanosAt(change, -1), nanosAt(change, 0), nanosAt(change, 1), nanosAt(change+1, 0)} {
				z.call("calendar.zoned_offset_nanos", name, zonedAt(at, name))
				z.call("DateTime.to_string", name, zonedAt(at, name))
			}
			for _, field := range zoneFields {
				z.call(field, name, zonedAt(nanosAt(change+z.rnd.Int63n(200_000)-100_000, z.rnd.Int63n(1_000_000_000)), name))
			}
			_, before := time.Unix(change-1, 0).In(loc).Zone()
			_, after := time.Unix(change, 0).In(loc).Zone()
			low, high := change+int64(min(before, after)), change+int64(max(before, after))
			readings := []int64{low - 1, low, (low + high) / 2, high - 1, high, low - 86400, high + 86400, low + z.rnd.Int63n(200_000) - 100_000}
			for _, reading := range readings {
				for mode := int64(1); mode <= 4; mode++ {
					z.call("calendar.zoned_in_zone_raw", name, readingAt(reading, 0), name, mode)
				}
			}
			mode := z.pick([]any{int64(0), int64(5), int64(-1), int64(256 + 4), int64(256 + 2), int64(math.MinInt64)})
			z.call("calendar.zoned_in_zone_raw", name, readingAt((low+high)/2, z.rnd.Int63n(1_000_000_000)), name, mode)
		}
		for _, start := range yearStarts(loc) {
			for _, second := range []int64{start - 1, start} {
				z.call("DateTime.year", name, zonedAt(nanosAt(second, 0), name))
				z.call("DateTime.to_string", name, zonedAt(nanosAt(second, 999_999_999), name))
			}
		}
		for range 200 {
			for _, field := range zoneFields {
				z.call(field, name, zonedAt(z.instant(), name))
			}
			z.call("calendar.zoned_in_zone_raw", name, z.naive(), name, int64(1+z.rnd.Intn(4)))
		}
	}
}

// readingAt is what a clock at UTC reads, some nanoseconds past second.
func readingAt(second, nanos int64) any {
	at := time.Unix(second, nanos).UTC()
	return rb.Struct("calendar.NaiveDateTime", "year", int64(at.Year()), "month", int64(at.Month()), "day", int64(at.Day()),
		"hour", int64(at.Hour()), "minute", int64(at.Minute()), "second", int64(at.Second()), "nanosecond", int64(at.Nanosecond()))
}

// zoneOddNames is texts that name no zone, or name one another way.
var zoneOddNames = []string{
	"", " ", "Local", "local", "UTC", "utc", "Utc", "UTC ", " UTC", "UTC0", "Z", "+00:00", "EST5EDT4", "America", "America/", "/America/New_York",
	"\\America\\New_York", "America\\New_York", "America//New_York", "America/./New_York", "./UTC", "../UTC", "America/../UTC", "UTC..", ".", "..",
	"america/new_york", "AMERICA/NEW_YORK", "America/New York", "America/New_York\x00", "America/New_York ", "Mars/Olympus", "Etc/GMT+15", "Etc/GMT 5",
	"posixrules", "zone.tab", "tzdata.zi", "localtime", "posix/UTC", "right/UTC", "Europe/Kyiv", "Europe/Kiev", "Zürich", "Europe/Zürich", "東京", "\u200b",
	"a\"b", "a\\b", "a\nb", "[UTC]", "UTC]", strings.Repeat("a", 5000),
}

// oddNames calls every function with a zone that may not exist.
func (z *zoneExport) oddNames() {
	names := slices.Clone(zoneOddNames)
	for range 300 {
		name := []rune(z.names[z.rnd.Intn(len(z.names))])
		at := z.rnd.Intn(len(name))
		switch z.rnd.Intn(3) {
		case 0:
			name = []rune(strings.ToLower(string(name)))
		case 1:
			name[at] ^= ' '
		default:
			name = slices.Delete(name, at, at+1)
		}
		names = append(names, string(name))
	}
	for _, name := range names {
		z.call("calendar.zoned_from_instant_in_raw", name, z.instant(), name)
		z.call("calendar.zoned_with_zone_raw", name, zonedAt(z.instant(), "Europe/Paris"), name)
		z.call("calendar.zoned_in_zone_raw", name, z.naive(), name, int64(4))
		z.call("calendar.zoned_parse_raw", name, "2026-06-15T12:00:00-04:00["+name+"]")
		for _, field := range zoneFields {
			z.call(field, name, zonedAt(z.instant(), name))
		}
		for _, unit := range zoneUnits {
			z.call(unit, name, zonedAt(z.instant(), name), z.int())
		}
	}
}

// zoneTexts is a text of each kind that is no DateTime, and some that are.
var zoneTexts = []string{
	"", "[", "]", "[]", "][", "[UTC", "UTC]", "2026-06-15T12:00:00Z", "2026-06-15T12:00:00Z[UTC", "2026-06-15T12:00:00ZUTC]", "2026-06-15T12:00:00Z[UTC] ",
	"2026-06-15T12:00:00Z[UTC]", "2026-06-15T12:00:00Z[]", "2026-06-15T12:00:00Z[Local]", "2026-06-15T12:00:00Z[UTC][u-ca=gregory]", "2026-06-15T12:00:00Z[!UTC]",
	"2026-06-15T12:00:00Z[[UTC]]", "2026-06-15T12:00:00Z [UTC]", "2026-06-15T12:00:00z[UTC]", "2026-06-15t12:00:00Z[UTC]", "2026-06-15 12:00:00Z[UTC]",
	"2026-06-15  12:00:00Z[UTC]", "2026-06-15T12:00:00[UTC]", "2026-06-15[UTC]", "T[UTC]", "Z[UTC]", "TZ[UTC]", "+[UTC]", "2026-06-15T+00:00[UTC]",
	"2026-06-15T12:00:00+[UTC]", "2026-06-15T12:00:00+0[UTC]", "2026-06-15T12:00:00+00[UTC]", "2026-06-15T12:00:00+000[UTC]", "2026-06-15T12:00:00+0530[UTC]",
	"2026-06-15T12:00:00+05:30[UTC]", "2026-06-15T12:00:00+05:300[UTC]", "2026-06-15T12:00:00+0:530[UTC]", "2026-06-15T12:00:00+05:30:15[UTC]",
	"2026-06-15T12:00:00+05:60[UTC]", "2026-06-15T12:00:00+18:00[UTC]", "2026-06-15T12:00:00+18:01[UTC]", "2026-06-15T12:00:00-18:00[UTC]",
	"2026-06-15T12:00:00-18:01[UTC]", "2026-06-15T12:00:00+99:59[UTC]", "2026-06-15T12:00:00+a5:00[UTC]", "2026-06-15T12:00:00+05:a0[UTC]",
	"2026-06-15T12:00:00−05:00[UTC]", "2026-06-15T12:00:00+é:0[UTC]", "2026-06-15T12:00:00-00:00[UTC]", "2026-06-15T12:00:00 +00:00[UTC]",
	"2026-06-15T12:00:00.5Z[UTC]", "2026-06-15T12:00:00.Z[UTC]", "2026-06-15T12:00:00,5Z[UTC]", "2026-06-15T12:00:00.1234567890Z[UTC]",
	"2026-06-15T12:00:00.12345678éZ[UTC]", "2026-06-15T12:00:00.+5Z[UTC]", "2026-06-15T12:00:00.5.5Z[UTC]", "2026-06-15T12:00:00.a+00:00[UTC]",
	"2026-06-15T12:00Z[UTC]", "2026-06-15T12Z[UTC]", "2026-06-15TZ[UTC]", "2026-06-15T120000Z[UTC]", "2026-06-15T12:00:00:00Z[UTC]", "2026-06-15T12::00Z[UTC]",
	"2026-06-15T1:2:3Z[UTC]", "2026-06-15T+1:+2:+3Z[UTC]", "2026-06-15T-1:00:00Z[UTC]", "2026-06-15T24:00:00Z[UTC]", "2026-06-15T23:60:00Z[UTC]",
	"2026-06-15T23:59:60Z[UTC]", "2026-06-15T99999999999999999999:00:00Z[UTC]", "2026-06-15Tbogus+00:00[UTC]", "bogusT12:00:00Z[UTC]",
	"2026-13-15T12:00:00Z[UTC]", "2026-00-15T12:00:00Z[UTC]", "2026-06-31T12:00:00Z[UTC]", "2026-06-00T12:00:00Z[UTC]", "2026-06-32T12:00:00Z[UTC]",
	"2026-02-29T12:00:00Z[UTC]", "2024-02-29T12:00:00Z[UTC]", "1900-02-29T12:00:00Z[UTC]", "2026-02-30Tbogus+00:00[UTC]", "2026-6-5T12:00:00Z[UTC]",
	"2026-06T12:00:00Z[UTC]", "2026-06-15-01T12:00:00Z[UTC]", "20260615T120000Z[UTC]", "26-06-15T12:00:00Z[UTC]", "a026-06-15T12:00:00Z[UTC]",
	"2026-a-15T12:00:00Z[UTC]", "2026-06-T12:00:00Z[UTC]", "0000-01-01T00:00:00Z[UTC]", "-0000-01-01T00:00:00Z[UTC]", "+0000-01-01T00:00:00Z[UTC]",
	"-000001-12-31T00:00:00Z[UTC]", "+123456789012345678901-06-15T12:00:00Z[America/New_York]", "10000-01-01T00:00:00Z[UTC]", "--2026-01-01T00:00:00Z[UTC]",
	"2026-06-15T12:00:00-05:00[America/New_York]", "2026-06-15T12:00:00-04:00[Mars/Olympus]", "2026-06-31T12:00:00-04:00[Mars/Olympus]",
	"1883-11-18T12:00:00-04:56[America/New_York]", "٢٠٢٦-06-15T12:00:00Z[UTC]", "２０２６-06-15T12:00:00Z[UTC]", "\"2026-06-15T12:00:00Z[UTC]\"",
}

func (z *zoneExport) texts() {
	const name = "calendar.zoned_parse_raw"
	parse := func(text string) {
		_, zone, _ := strings.Cut(text, "[")
		z.call(name, strings.TrimSuffix(zone, "]"), text)
	}
	for _, text := range zoneTexts {
		parse(text)
	}
	for range 12000 {
		zone := z.names[z.rnd.Intn(len(z.names))]
		if z.rnd.Intn(2) == 0 {
			zone = zoneSample[z.rnd.Intn(len(zoneSample))]
		}
		parse(z.mangled(z.told("DateTime.to_string", zonedAt(z.instant(), zone))).(string))
	}
}

// zoneUnits is the functions that move a DateTime by a number of a unit, the
// longest first.
var zoneUnits = []string{
	"calendar.zoned_add_years", "calendar.zoned_add_months", "calendar.zoned_add_days", "calendar.zoned_add_hours", "calendar.zoned_add_minutes",
	"calendar.zoned_add_seconds", "calendar.zoned_add_milliseconds", "calendar.zoned_add_microseconds", "calendar.zoned_add_nanoseconds",
}

// arithmetic moves by each unit from moments near a change, by as much as lands
// near it from the other side, and from any moment by any number.
func (z *zoneExport) arithmetic() {
	changes := map[string][]int64{}
	for _, name := range zoneSample {
		changes[name] = zoneChanges(z.loaded[name])
	}
	seconds := []int64{365 * 86400, 30 * 86400, 86400, 3600, 60, 1}
	for i, unit := range zoneUnits {
		for range 2500 {
			name := zoneSample[z.rnd.Intn(len(zoneSample))]
			at := changes[name]
			if len(at) == 0 {
				z.call(unit, name, zonedAt(z.instant(), name), int64(z.rnd.Intn(100)-50))
				continue
			}
			change := at[z.rnd.Intn(len(at))]
			var from, by int64
			if i < len(seconds) {
				by = z.rnd.Int63n(40) - 20
				from = change - by*seconds[i] + z.rnd.Int63n(14400) - 7200
			} else {
				per := []int64{1_000, 1_000_000, 1_000_000_000}[i-len(seconds)]
				by = (z.rnd.Int63n(14400) - 7200) * per
				from = change - by/per + z.rnd.Int63n(7200) - 3600
				by += z.rnd.Int63n(1000)
			}
			z.call(unit, name, zonedAt(nanosAt(from, z.rnd.Int63n(1_000_000_000)), name), by)
		}
		for range 500 {
			name := z.names[z.rnd.Intn(len(z.names))]
			z.call(unit, name, zonedAt(z.instant(), name), z.int())
		}
	}
}
