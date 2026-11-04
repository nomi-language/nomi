package vm

import (
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"io"
	"os"
	"strings"

	"github.com/nomi-language/nomi/rt"
)

// The embedded files a program names (ir.ConstEmbedded) are entered in the
// machine's table when its `embed` runs, and read through their source when
// the program reads one (rt.EmbeddedRead). A machine reads them from disk
// unless its host says otherwise (WithEmbeddedSource): a built program
// reads them from its image, and an in-memory program from its data files.

// WithEmbeddedSource makes src where the machine reads its embedded files'
// contents. Without it they are read from disk (DiskEmbedded), as `nomi
// run` reads them.
func (m *Machine) WithEmbeddedSource(src rt.EmbeddedSource) *Machine {
	m.embedded = rt.NewEmbeddedFiles(src)
	return m
}

// DiskEmbedded reads an embedded file from its source on disk, each time
// the program reads it, and answers it only when it is as the program was
// compiled with it: the same size and SHA-256. A file changed, replaced or
// removed since is an error naming what changed, never other contents
// served as the file's.
type DiskEmbedded struct{}

func (DiskEmbedded) ReadEmbedded(f rt.EmbeddedFile) (rt.Bytes, error) {
	file, err := os.Open(f.Source)
	if err != nil {
		return "", fmt.Errorf("%v; it was removed or moved after the program was compiled. Run the program again", err)
	}
	defer file.Close()
	var b strings.Builder
	b.Grow(int(f.Size))
	h := sha256.New()
	// One byte more than the file had, so a file that grew is caught
	// without reading what it grew by.
	n, err := io.Copy(io.MultiWriter(&b, h), io.LimitReader(file, f.Size+1))
	if err != nil {
		return "", err
	}
	if n != f.Size || hex.EncodeToString(h.Sum(nil)) != f.Sum {
		return "", fmt.Errorf("%s changed after the program was compiled (it had %d bytes; it has %s now). "+
			"An embedded file's contents are the ones the program was compiled with: run the program again",
			f.Source, f.Size, grownSize(n, f.Size))
	}
	return rt.Bytes(b.String()), nil
}

// grownSize says how many bytes a file read up to one past its old size
// had.
func grownSize(n, was int64) string {
	if n > was {
		return fmt.Sprintf("more than %d", was)
	}
	return fmt.Sprintf("%d", n)
}
