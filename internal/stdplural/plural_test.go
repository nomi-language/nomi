package stdplural

import (
	"testing"

	"github.com/nomi-language/nomi/internal/cldrdata"
)

func TestCardinal(t *testing.T) {
	for _, c := range []struct {
		locale, value string
		want          cldrdata.Category
	}{
		{"en", "1", cldrdata.One},
		{"en", "1.0", cldrdata.Other},
		{"en", "-1", cldrdata.One},
		{"en-US-u-nu-latn", "1", cldrdata.One},
		{"pl", "22", cldrdata.Few},
		{"pl", "12", cldrdata.Many},
		{"pl", "1000000000000000000000002", cldrdata.Few},
		{"pl", "1000000000000000000000012", cldrdata.Many},
		{"ru", "21", cldrdata.One},
		{"ar", "103", cldrdata.Few},
		{"cy", "6", cldrdata.Many},
		{"fr", "1.5", cldrdata.One},
		{"pt", "0", cldrdata.One},
		{"pt-PT", "0", cldrdata.Other},
		{"pt-AO", "0", cldrdata.One},
		{"zh-Hant-HK", "1", cldrdata.Other},
		{"ja", "1", cldrdata.Other},
		{"und", "1", cldrdata.Other},
		{"qaa", "1", cldrdata.Other},
	} {
		if got := cldrdata.Category(FFICardinalTag(c.locale, c.value)); got != c.want {
			t.Errorf("cardinal(%s, %s) = %s, want %s", c.locale, c.value, got, c.want)
		}
	}
}

func TestOrdinal(t *testing.T) {
	want := map[int64]cldrdata.Category{1: cldrdata.One, 2: cldrdata.Two, 3: cldrdata.Few, 4: cldrdata.Other,
		11: cldrdata.Other, 12: cldrdata.Other, 13: cldrdata.Other, 21: cldrdata.One, 22: cldrdata.Two, 23: cldrdata.Few,
		-1: cldrdata.One}
	for n, c := range want {
		if got := cldrdata.Category(FFIOrdinalTag("en", n)); got != c {
			t.Errorf("ordinal(en, %d) = %s, want %s", n, got, c)
		}
	}
}
