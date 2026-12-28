package main

import (
	"archive/tar"
	"bytes"
	"compress/gzip"
	"strings"
)

// archives are the bodies of archives that hold what a repository's should
// not, that are cut, or that write their names in the other forms a tar has.
func (e *packagesExport) archives() []string {
	pack := func(headers ...tar.Header) []byte {
		var out bytes.Buffer
		w := tar.NewWriter(&out)
		for _, h := range headers {
			// A file's Linkname is its content here.
			body := h.Linkname
			if h.Typeflag == tar.TypeReg {
				h.Linkname, h.Size = "", int64(len(body))
			}
			if h.Mode == 0 {
				h.Mode = 0o644
			}
			if err := w.WriteHeader(&h); err != nil {
				e.t.Fatal(err)
			}
			if h.Typeflag == tar.TypeReg {
				_, _ = w.Write([]byte(body))
			}
		}
		if err := w.Close(); err != nil {
			e.t.Fatal(err)
		}
		return out.Bytes()
	}
	zip := func(data []byte) string {
		var out bytes.Buffer
		w := gzip.NewWriter(&out)
		_, _ = w.Write(data)
		_ = w.Close()
		return out.String()
	}
	file := func(name, text string) tar.Header {
		return tar.Header{Typeflag: tar.TypeReg, Name: name, Linkname: text}
	}
	dir := func(name string) tar.Header {
		return tar.Header{Typeflag: tar.TypeDir, Name: name, Mode: 0o755}
	}
	manifest := file("top/nomi.toml", packageText("greet"))
	whole := pack(dir("top/"), manifest, file("top/main.nomi", strings.Repeat("# a line\n", 200)))
	damaged := bytes.Clone(whole)
	damaged[2] ^= 1
	packed := zip(whole)
	long := strings.Repeat("a_long_name/", 25) + "x.txt"
	gnu := file("top/"+long, "gnu\n")
	gnu.Format = tar.FormatGNU
	pax := file("top/"+long+".pax", "pax\n")
	pax.Format = tar.FormatPAX
	split := file("top/"+strings.Repeat("d/", 60)+"y.txt", "ustar\n")
	split.Format = tar.FormatUSTAR
	big := file("top/big.txt", "size\n")
	big.Format, big.PAXRecords = tar.FormatPAX, map[string]string{"comment": "said"}
	out := []string{
		"", "not gzip", packed[:len(packed)/2], packed[:len(packed)-4], packed[:len(packed)-1] + "x",
		zip(nil), zip(whole[:600]), zip(whole[:1500]), zip(whole[:len(whole)-1024]),
		zip(whole[:len(whole)-1100]), zip(damaged),
	}
	for _, headers := range [][]tar.Header{
		{},
		{dir("top/")},
		{manifest, file("other/x", "")},
		{manifest, file("alone", "")},
		{manifest, file("top/../../x", "")},
		{manifest, file("top/a/../b", "")},
		{manifest, file("top//b", "")},
		{manifest, file("/top/b", "")},
		{manifest, file(`top/a\b`, "")},
		{manifest, file("top/a\nb", "")},
		{manifest, file("top/..", "")},
		{manifest, {Typeflag: tar.TypeFifo, Name: "top/pipe"}},
		{manifest, {Typeflag: tar.TypeChar, Name: "top/dev"}},
		{manifest, manifest},
		{manifest, file("top/a", ""), file("top/a/b", "")},
		{manifest, {Typeflag: tar.TypeLink, Name: "top/hard", Linkname: "top/nomi.toml"}},
		{file("./top/nomi.toml", packageText("greet")), gnu, pax, split, big},
	} {
		out = append(out, zip(pack(headers...)))
	}
	return out
}
