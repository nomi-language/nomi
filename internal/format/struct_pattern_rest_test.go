package format

import "testing"

// A struct pattern's rest, `..`, prints as its last element, laid out as a
// field: inline after the fields, on a line of its own when the pattern
// breaks, and with the comments written beside it.
func TestFormat_StructPatternRestRoundTrips(t *testing.T) {
	for _, src := range []string{
		"fn f(u: User) -> Int\n    case u\n        User{name: \"a\", ..} -> 1\n        User{..}            -> 0\n    end\nend\n",
		"fn f(p: Pay) -> Int\n    case p\n        .Paid{total:, ..} -> total\n        .Owed{..}         -> 0\n    end\nend\n",
		"fn f(u: User) -> String\n    {name:, ..} = u\n    name\nend\n",
		"fn f(User{age:, ..}) -> Int\n    age\nend\n",
		"fn f(u: User) -> String\n    User{\n        name:,\n        age: _,\n        ..,\n    } = u\n\n    name\nend\n",
		"fn f(u: User) -> String\n    User{\n        name:,\n        // the rest is not read\n        .., // on purpose\n    } = u\n\n    name\nend\n",
	} {
		if got := formatTwice(t, src); got != src {
			t.Errorf("got:\n%s\nwant:\n%s", got, src)
		}
		if err := SameMeaning(src, src); err != nil {
			t.Fatal(err)
		}
	}
}

// Spacing around the rest is normalized, and a pattern too wide for its
// line breaks with the rest on a line of its own.
func TestFormat_StructPatternRestBreaksAsAField(t *testing.T) {
	formatsKeepingMeaning(t,
		"fn f(u: User) -> String\n    User{ name: ,  .. } = u\n    name\nend\n",
		"fn f(u: User) -> String\n    User{name:, ..} = u\n    name\nend\n")
	formatsKeepingMeaning(t,
		"fn f(u: Account) -> String\n    Account{display_name:, primary_email_address:, secondary_email_address:, tertiary_email:, ..} = u\n    display_name\nend\n",
		"fn f(u: Account) -> String\n    Account{\n        display_name:,\n        primary_email_address:,\n        secondary_email_address:,\n        tertiary_email:,\n        ..,\n    } = u\n\n    display_name\nend\n")
}
