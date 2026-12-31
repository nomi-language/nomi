//go:build js || wasip1

package stdsystem

import "runtime/metrics"

// resident is every byte Go's runtime has obtained, all of it from the
// module's own memory: a module is told of no other.
func resident() int64 {
	total := []metrics.Sample{{Name: "/memory/classes/total:bytes"}}
	metrics.Read(total)
	if total[0].Value.Kind() != metrics.KindUint64 {
		return 0
	}
	return int64(total[0].Value.Uint64())
}
