package irbuild

import (
	"testing"
)

// A trap inside the stdlib is reported at the program's call into it, with
// the trap's own words after the line (internal/vm/stdlibfault.go). Each
// fixture's record in irbuild.expect pins its whole transcript, and
// TestIRGolden_RecordsMatchTheVM runs it again on the VM; this names the
// line each one must report, so a record regenerated with a std line in it
// fails here.
func TestIRStdlibTrap_ReportsTheProgramsLine(t *testing.T) {
	for name, want := range map[string]string{
		// The trap is in the host function Money's `+` calls in std/money/format.nomi.
		"stdlib_trap_money.nomi": "line 11: Money.add: the amounts are in two currencies, EUR and USD\n",
		// The zero divisor is in std/int.nomi's `remainder`.
		"stdlib_trap_remainder.nomi": "line 8: division by zero\n",
		// Instant's Add impl and the host function it ends in: the
		// program's line is its `+`.
		"stdlib_trap_deep.nomi": "line 16: Instant out of range: 10800000000000000000 nanoseconds from the epoch is past what an Instant holds, the years 1677 to 2262; Instant.try_add and Instant.try_subtract return None instead\n",
		// The lambda's own line, not the `Iter.map` stage's (line 10).
		"stdlib_trap_lambda.nomi": "line 12: division by zero\n",
		// A host function's text names no line; the call's is put first.
		"stdlib_trap_host.nomi": "line 17: Int.pow: exponent 100000000000 is too large: the power would have more than 17179869184 bits\n",
	} {
		t.Run(name, func(t *testing.T) {
			got := goldenReference(t, fixture(name))
			if got.exit != 1 || got.stdout != "before\n" || got.stderr != want {
				t.Fatalf("%s:\n%s\nwant stdout %q and stderr %q", name, got, "before\n", want)
			}
		})
	}
}
