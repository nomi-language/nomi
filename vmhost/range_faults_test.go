package vmhost_test

import (
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// A std function given a value past what its Go side holds stops the
// program with the function's own text at the call's line: the program's
// fault, never a machine limit (a host adapter that recovered the trap
// reported it as one) and never a wrapped answer.
func TestRun_AValuePastAStdRangeIsTheProgramsFault(t *testing.T) {
	cases := []struct {
		name, src, want string
	}{
		{"Decimal scale", `import
    std::io
    std::decimal.RoundingMode
end

fn main()
    io.print(Decimal.round(1.5d, 4294967298, RoundingMode.HalfEven))
end
`, "line 7: Decimal.round: scale 4294967298 is past a Decimal's, which is -2147483648 to 2147483647"},
		{"Date plus days", `import
    std::io
    std::calendar.{Date, Days}
end

fn main()
    io.print(Date"2026-01-01" + Days(9223372036854775807))
end
`, "line 7: Date out of range: 2026-01-01T00:00:00 plus 9223372036854775807 days is past what a Date holds, about 292 billion years either way"},
		{"DateTime past a Date", `import
    std::io
    std::calendar.{DateTime, Years}
end

fn main()
    d = DateTime.parse("2026-01-01T00:00:00+00:00[UTC]")
    case d
        Ok(at) -> io.print(at + Years(300_000_000_000))
        Err(e) -> io.print(e)
    end
end
`, "line 9: Date out of range: 2026-01-01T00:00:00 plus 300000000000 years is past what a Date holds, about 292 billion years either way"},
		{"OffsetDateTime past a Date", `import
    std::io
    std::calendar.OffsetDateTime
    std::duration.Duration
end

fn main()
    io.print(OffsetDateTime"2026-01-01T00:00:00Z" + Duration.hours(3_000_000_000_000_000))
end
`, "line 8: Date out of range: 2026-01-01T00:00:00+00:00 plus 3000000000000000h is past what a Date holds, about 292 billion years either way"},
		{"TLS cipher suite", `import
    std::io
    std::tls
end

fn main()
    case tls.ClientConfig.host(tls.ClientConfig{cipher_suites: Some([0x1C02F])})
        Ok(_)  -> io.print("built")
        Err(e) -> io.print(e)
    end
end
`, "line 7: tls: cipher suite 0x1C02F is past a suite ID's 16 bits, 0x0000 to 0xFFFF"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			_, err := runVM(t, c.src)
			if b, blocked := vmhost.IsBlocked(err); blocked {
				t.Fatalf("reported as the VM's limit: %q", b.Reasons)
			}
			if err == nil || err.Error() != c.want {
				t.Fatalf("error %v, want %q", err, c.want)
			}
		})
	}
}
