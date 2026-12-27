//! Words, sentences and lines (rt/segment.go).
//!
//! The rules are those of github.com/rivo/uniseg, which the Go runtime uses:
//! UAX #29's and UAX #14's of Unicode 15.0, ported from its state machines
//! (wordrules.go, sentencerules.go, linerules.go) with what they do beyond
//! the annexes kept. Each machine reads one code point at a time. A code
//! point may look ahead, and U+FFFD ends what it sees, as the end of the text
//! does.

use nomi_num::Int;
use nomi_text::grapheme::graphemes;

use crate::width::{cluster_width, width};
use crate::{class, tables};

/// The state after a code point, what is between it and the one before, and
/// the number of the rule that says so.
type Rule<S, B> = Option<(S, B, u16)>;

/// The rule for this state and property. With none for the two together, the
/// property's rule gives the next state, and of the state's rule and the
/// property's the one with the lower number says what is between. A state or
/// property of `None` is one no rule names, and `any` stands for every state.
fn resolve<S: Copy, P: Copy, B>(
    rule: impl Fn(S, Option<P>) -> Rule<S, B>,
    any: S,
    state: Option<S>,
    prop: Option<P>,
) -> Rule<S, B> {
    if let Some(found) = state.and_then(|s| rule(s, prop)) {
        return Some(found);
    }
    match (state.and_then(|s| rule(s, None)), rule(any, prop)) {
        (Some(by_state), Some(by_prop)) if by_state.2 < by_prop.2 => {
            Some((by_prop.0, by_state.1, by_state.2))
        }
        (_, Some(by_prop)) => Some(by_prop),
        (by_state, None) => by_state,
    }
}

/// The code points a rule sees ahead in `rest`.
fn ahead(rest: &str) -> impl Iterator<Item = char> + '_ {
    rest.chars()
        .take_while(|&c| c != char::REPLACEMENT_CHARACTER)
}

/// `s` cut wherever `step` says a segment ends before a code point.
fn segments<S: Copy>(s: &str, step: fn(Option<S>, char, &str) -> (S, bool)) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut state = None;
    for (i, c) in s.char_indices() {
        let (next, cut) = step(state, c, &s[i + c.len_utf8()..]);
        if cut && i > 0 {
            out.push(&s[start..i]);
            start = i;
        }
        state = Some(next);
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// `String.word_segments`.
pub(crate) fn words(s: &str) -> Vec<&str> {
    segments(s, word_step)
}

/// `String.sentences`.
pub(crate) fn sentences(s: &str) -> Vec<&str> {
    segments(s, sentence_step)
}

/// A code point's word break property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Word {
    Cr,
    Lf,
    Newline,
    Extend,
    Zwj,
    RegionalIndicator,
    ExtendedPictographic,
    WSegSpace,
    DoubleQuote,
    SingleQuote,
    MidNumLet,
    MidLetter,
    MidNum,
    Numeric,
    ExtendNumLet,
    ALetter,
    HebrewLetter,
    Katakana,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WordAt {
    Any,
    /// After a code point of this property.
    After(Word),
    /// In the middle of a word, as in "can't".
    MidWord,
    /// In the middle of a Hebrew word, at a double quote.
    MidHebrew,
    /// In the middle of a number, as in "3.14".
    MidNumber,
    OddIndicators,
    EvenIndicators,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct WordState {
    at: WordAt,
    /// Whether a zero width joiner was the last code point.
    joined: bool,
}

fn word_rule(state: WordAt, prop: Option<Word>) -> Rule<WordAt, bool> {
    use Word::*;
    use WordAt::{After, Any, MidHebrew, MidNumber, MidWord};
    let Some(p) = prop else {
        // WB3a
        return matches!(state, After(Newline | Cr | Lf)).then_some((Any, true, 31));
    };
    Some(match (state, p) {
        // WB3b
        (Any, Newline | Cr | Lf) => (After(p), true, 32),
        // WB3
        (After(Cr), Lf) => (After(p), false, 30),
        // WB3d
        (After(WSegSpace), WSegSpace) => (After(p), false, 34),
        // WB5
        (After(ALetter | HebrewLetter), ALetter | HebrewLetter) => (After(p), false, 50),
        // WB7
        (MidWord, ALetter | HebrewLetter) => (After(p), false, 70),
        // WB7a
        (After(HebrewLetter), SingleQuote) => (Any, false, 71),
        // WB7c
        (MidHebrew, HebrewLetter) => (After(p), false, 73),
        // WB8
        (After(Numeric), Numeric) => (After(p), false, 80),
        // WB9
        (After(ALetter | HebrewLetter), Numeric) => (After(p), false, 90),
        // WB10
        (After(Numeric), ALetter | HebrewLetter) => (After(p), false, 100),
        // WB11
        (MidNumber, Numeric) => (After(p), false, 110),
        // WB13
        (After(Katakana), Katakana) => (After(p), false, 130),
        // WB13a
        (After(ALetter | HebrewLetter | Numeric | Katakana | ExtendNumLet), ExtendNumLet) => {
            (After(p), false, 131)
        }
        // WB13b
        (After(ExtendNumLet), ALetter | HebrewLetter | Numeric | Katakana) => {
            (After(p), false, 132)
        }
        (Any, WSegSpace | ALetter | HebrewLetter | Numeric | Katakana | ExtendNumLet) => {
            (After(p), true, 9990)
        }
        _ => return None,
    })
}

fn word_step(state: Option<WordState>, c: char, rest: &str) -> (WordState, bool) {
    use Word::*;
    use WordAt::{After, Any, EvenIndicators, MidHebrew, MidNumber, MidWord, OddIndicators};
    let prop = class(tables::WORD, c);
    let to = |at, joined| WordState { at, joined };

    // WB4, WB3a before it.
    if let Some(Zwj | Extend) = prop {
        let joined = prop == Some(Zwj);
        return match state {
            None => (to(Any, joined), false),
            Some(s) if matches!(s.at, After(Newline | Cr | Lf)) => (to(Any, joined), true),
            Some(s) if joined => (to(s.at, true), false),
            Some(s) if s == to(After(WSegSpace), false) || s == to(Any, true) => {
                (to(Any, false), false)
            }
            Some(s) => (s, false),
        };
    }
    // WB3c
    if prop == Some(ExtendedPictographic) && state.is_some_and(|s| s.joined) {
        return (to(Any, false), false);
    }

    let state = state.map(|s| s.at);
    let (next, cut, rule) = resolve(word_rule, Any, state, prop).unwrap_or((Any, true, 9990));

    let after_letter = matches!(state, Some(After(ALetter | HebrewLetter)));
    let after_number = state == Some(After(Numeric));
    let in_middle = matches!(
        prop,
        Some(MidLetter | MidNumLet | SingleQuote | DoubleQuote | MidNum)
    );
    if rule > 60 && (after_letter || after_number) && in_middle {
        let far = ahead(rest)
            .map(|c| class(tables::WORD, c))
            .find(|p| !matches!(p, Some(Extend | Zwj)))
            .flatten();
        // WB6
        if after_letter
            && matches!(prop, Some(MidLetter | MidNumLet | SingleQuote))
            && matches!(far, Some(ALetter | HebrewLetter))
        {
            return (to(MidWord, false), false);
        }
        // WB7b
        if rule > 72
            && state == Some(After(HebrewLetter))
            && prop == Some(DoubleQuote)
            && far == Some(HebrewLetter)
        {
            return (to(MidHebrew, false), false);
        }
        // WB12
        if rule > 120
            && after_number
            && matches!(prop, Some(MidNum | MidNumLet | SingleQuote))
            && far == Some(Numeric)
        {
            return (to(MidNumber, false), false);
        }
    }
    // WB15 and WB16
    if next == Any && prop == Some(RegionalIndicator) {
        return if state == Some(OddIndicators) {
            (to(EvenIndicators, false), false)
        } else {
            (to(OddIndicators, false), true)
        };
    }
    (to(next, false), cut)
}

/// A code point's sentence break property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sentence {
    Cr,
    Lf,
    Sep,
    Extend,
    Sp,
    Lower,
    Upper,
    OLetter,
    Numeric,
    ATerm,
    SContinue,
    STerm,
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SentenceAt {
    Any,
    Cr,
    Separator,
    Upper,
    Lower,
    /// After a full stop, and one a cased letter is before.
    Stop,
    StopAfterCased,
    StopClose,
    StopSpace,
    /// After a mark that always ends a sentence, such as "!".
    End,
    EndClose,
    EndSpace,
}

fn sentence_rule(state: SentenceAt, prop: Option<Sentence>) -> Rule<SentenceAt, bool> {
    use Sentence as P;
    use SentenceAt::*;
    let ended = matches!(
        state,
        Stop | StopAfterCased | StopClose | StopSpace | End | EndClose | EndSpace
    );
    let Some(p) = prop else {
        return match state {
            // SB4
            Separator | Cr => Some((Any, true, 40)),
            // SB11
            _ => ended.then_some((Any, true, 110)),
        };
    };
    let (next, rule) = match (state, p) {
        // SB3
        (Any, P::Cr) => (Cr, 9990),
        (Cr, P::Lf) => (Separator, 30),
        // SB4
        (Any, P::Sep | P::Lf) => (Separator, 9990),
        // SB6
        (Any, P::ATerm) => (Stop, 9990),
        (Stop | StopAfterCased, P::Numeric) => (Any, 60),
        // SB7
        (Any, P::Upper) => (Upper, 9990),
        (Any, P::Lower) => (Lower, 9990),
        (Upper | Lower, P::ATerm) => (StopAfterCased, 70),
        (StopAfterCased, P::Upper) => (Upper, 70),
        // SB8a
        (Any, P::STerm) => (End, 9990),
        (_, P::SContinue) if ended => (Any, 81),
        (_, P::ATerm) if ended => (Stop, 81),
        (_, P::STerm) if ended => (End, 81),
        // SB9
        (Stop | StopAfterCased | StopClose, P::Close) => (StopClose, 90),
        (Stop | StopAfterCased | StopClose, P::Sp) => (StopSpace, 90),
        (End | EndClose, P::Close) => (EndClose, 90),
        (End | EndClose, P::Sp) => (EndSpace, 90),
        (Stop | StopAfterCased | StopClose | End | EndClose, P::Sep | P::Cr | P::Lf) => {
            (Separator, 90)
        }
        // SB10. uniseg has no rule for a separator after EndSpace.
        (StopSpace, P::Sp) => (StopSpace, 100),
        (EndSpace, P::Sp) => (EndSpace, 100),
        (StopSpace, P::Sep | P::Cr | P::Lf) => (Separator, 100),
        _ => return None,
    };
    Some((next, false, rule))
}

fn sentence_step(state: Option<SentenceAt>, c: char, rest: &str) -> (SentenceAt, bool) {
    use Sentence as P;
    use SentenceAt::*;
    let prop = class(tables::SENTENCE, c);
    // SB5
    if prop == Some(P::Extend) {
        return match state {
            None | Some(Separator | Cr) => (Any, true),
            Some(state) => (state, false),
        };
    }
    let (next, cut, rule) = resolve(sentence_rule, Any, state, prop).unwrap_or((Any, false, 9990));
    // SB8
    if rule > 80 && matches!(state, Some(Stop | StopAfterCased | StopClose | StopSpace)) {
        let decides = |p: &P| {
            use Sentence::*;
            matches!(p, OLetter | Upper | Lower | Sep | Cr | Lf | ATerm | STerm)
        };
        let first = std::iter::once(prop)
            .chain(ahead(rest).map(|c| class(tables::SENTENCE, c)))
            .flatten()
            .find(decides);
        if first == Some(P::Lower) {
            return (Lower, false);
        }
    }
    (next, cut)
}

/// A code point's line break class. Rule LB1 is in the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Bk,
    Cm,
    Cr,
    Lf,
    Nl,
    Sp,
    Zw,
    Wj,
    Zwj,
    Gl,
    Ba,
    Bb,
    B2,
    Hy,
    Cb,
    Cl,
    Cp,
    Ex,
    In,
    Ns,
    Op,
    Qu,
    Is,
    Nu,
    Po,
    Pr,
    Sy,
    Al,
    Hl,
    Id,
    Eb,
    Em,
    H2,
    H3,
    Jl,
    Jv,
    Jt,
    Ri,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LineAt {
    Any,
    /// After a code point of this class. One of class Em leaves Id.
    After(Line),
    QuoteSpaces,
    CloseSpaces,
    B2Spaces,
    /// After a hyphen that follows a Hebrew letter.
    HebrewHyphen,
    /// In a number of two or more parts, after this one of them.
    Number(Line),
    OddIndicators,
    EvenIndicators,
    /// After a pictograph that is not assigned.
    Unassigned,
}

#[derive(Clone, Copy)]
struct LineState {
    at: LineAt,
    /// Whether a zero width joiner was the last code point.
    joined: bool,
    /// Whether it was a closing parenthesis that is not East Asian.
    narrow_close: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Break {
    No,
    Can,
    Must,
}

fn line_rule(state: LineAt, class: Option<Line>) -> Rule<LineAt, Break> {
    use Break::*;
    use Line::*;
    use LineAt::*;
    let Some(p) = class else {
        return Some(match state {
            After(Bk) => (Any, Must, 40),
            After(Cr | Lf | Nl) => (Any, Must, 50),
            After(Zw) => (Any, Can, 80),
            After(Wj) => (Any, No, 110),
            After(Gl) => (Any, No, 120),
            After(Op) => (Any, No, 140),
            After(Sp) | QuoteSpaces | CloseSpaces | B2Spaces => (Any, Can, 180),
            After(Qu) => (Any, No, 190),
            After(Cb) => (Any, Can, 200),
            After(Bb) => (Any, No, 210),
            HebrewHyphen => (Any, No, 211),
            _ => return None,
        });
    };
    let own = After(if p == Em { Id } else { p });
    Some(match (state, p) {
        (Any, Bk | Cr | Lf | Nl) => (own, No, 60),
        (Any, Sp | Zw) => (own, No, 70),
        (Any, Wj) => (own, No, 110),
        (Any, Ex) => (own, No, 130),
        (Any, Qu) => (own, No, 190),
        (Any, Cb) => (own, Can, 200),
        (Any, Ba | Hy | Ns) => (own, No, 210),
        (Any, In) => (Any, No, 220),
        (Any, Cm | Zwj | Ri) => return None,
        (Any, _) => (own, Can, 310),
        // LB5
        (After(Cr), Lf) => (own, No, 50),
        // LB7, and the spaces LB8 and LB14 to LB17 look past.
        (After(Zw | Op), Sp) => (state, No, 70),
        (After(Qu), Sp) => (QuoteSpaces, No, 70),
        (After(Cl | Cp) | Number(Cl | Cp), Sp) => (CloseSpaces, No, 70),
        (After(B2), Sp) => (B2Spaces, No, 70),
        // LB15
        (After(Qu) | QuoteSpaces, Op) => (own, No, 150),
        // LB16
        (After(Cl | Cp) | Number(Cl | Cp) | CloseSpaces, Ns) => (own, No, 160),
        // LB17
        (After(B2) | B2Spaces, B2) => (own, No, 170),
        // LB21a
        (After(Hl), Hy | Ba) => (HebrewHyphen, No, 210),
        // LB21b
        (After(Sy) | Number(Sy), Hl) => (own, No, 212),
        // LB23
        (After(Al | Hl), Nu) => (own, No, 230),
        (After(Nu) | Number(Nu), Al | Hl) => (own, No, 230),
        // LB23a
        (After(Pr), Id | Eb | Em) => (own, No, 231),
        (After(Id | Eb), Po) => (own, No, 231),
        // LB24
        (After(Pr | Po), Al | Hl) => (own, No, 240),
        (After(Al | Hl), Pr | Po) => (own, No, 240),
        // LB25
        (After(Pr | Po | Op | Hy), Nu) => (own, No, 250),
        (After(Nu) | Number(Nu | Sy | Is), Nu | Sy | Is | Cl | Cp) => (Number(p), No, 250),
        (After(Nu) | Number(_), Po | Pr) => (own, No, 250),
        // LB26
        (After(Jl), Jl | Jv | H2 | H3) => (own, No, 260),
        (After(Jv | H2), Jv | Jt) => (own, No, 260),
        (After(Jt | H3), Jt) => (own, No, 260),
        // LB27
        (After(Jl | Jv | Jt | H2 | H3), Po) => (own, No, 270),
        (After(Pr), Jl | Jv | Jt | H2 | H3) => (own, No, 270),
        // LB28
        (After(Al | Hl), Al | Hl) => (own, No, 280),
        // LB29
        (After(Is) | Number(Is), Al | Hl) => (own, No, 290),
        _ => return None,
    })
}

fn line_class(c: char) -> Line {
    class(tables::LINE, c).unwrap_or(Line::Al)
}

fn east_asian(c: char) -> bool {
    class(tables::EAST_ASIAN, c).is_some()
}

fn line_step(state: Option<LineState>, c: char, rest: &str) -> (LineState, Break) {
    let (at, joined, found) = line_transition(state, c, rest);
    let closes = matches!(at, LineAt::After(Line::Cp) | LineAt::Number(Line::Cp));
    let next = LineState {
        at,
        joined,
        narrow_close: closes && !joined && !east_asian(c),
    };
    // LB8a
    let after_joiner = state.is_some_and(|s| s.joined);
    (next, if after_joiner { Break::No } else { found })
}

/// The state after `c`, whether `c` is a joiner, and the break before it.
fn line_transition(state: Option<LineState>, c: char, rest: &str) -> (LineAt, bool, Break) {
    use Break::*;
    use Line::*;
    use LineAt::*;
    let class = line_class(c);
    let narrow_close = state.is_some_and(|s| s.narrow_close);
    let state = state.map(|s| s.at);

    // LB9 and LB10
    if matches!(class, Cm | Zwj) {
        let joined = class == Zwj;
        return match state {
            None | Some(After(Bk | Cr | Lf | Nl)) => (After(Al), joined, Must),
            Some(After(Sp | Zw) | QuoteSpaces | CloseSpaces | B2Spaces) => (After(Al), joined, Can),
            Some(state) => (state, joined, No),
        };
    }

    let resolved = resolve(line_rule, Any, state, Some(class));
    let (next, found, rule) = resolved.unwrap_or((Any, Can, 310));
    let to = |at, found| (at, false, found);

    // LB12a
    let glued = !matches!(
        state,
        Some(After(Sp | Ba | Hy) | HebrewHyphen | QuoteSpaces | CloseSpaces | B2Spaces)
    );
    if rule > 121 && class == Gl && glued {
        return to(After(Gl), No);
    }
    // LB13
    let in_number = matches!(state, Some(After(Nu) | Number(Nu)));
    if rule > 130 && !in_number && matches!(class, Cl | Cp | Is | Sy) {
        return to(After(class), No);
    }
    // LB25, which looks one code point ahead. After a hyphen uniseg looks
    // whatever the state and the rule.
    let affixed = rule > 250 && matches!(state, Some(After(Pr | Po))) && class == Op;
    if (affixed || class == Hy) && ahead(rest).next().is_some_and(|c| line_class(c) == Nu) {
        return to(After(Nu), No);
    }
    // LB30
    if rule > 300 {
        if matches!(state, Some(After(Al | Hl | Nu) | Number(Nu))) && class == Op {
            if !east_asian(c) {
                return to(After(Op), No);
            }
        } else if narrow_close && matches!(class, Al | Hl | Nu) {
            return to(After(class), No);
        }
    }
    // LB30a
    if next == Any && class == Ri {
        return if state == Some(OddIndicators) {
            to(EvenIndicators, No)
        } else {
            to(OddIndicators, found)
        };
    }
    // LB30b
    if rule > 302 {
        // uniseg takes the state it has after a mandatory break here.
        if class == Em && matches!(state, Some(After(Eb) | Unassigned)) {
            return to(After(Bk), No);
        }
        if crate::class(tables::EMOJI_UNASSIGNED, c).is_some() {
            return to(Unassigned, Can);
        }
    }
    to(next, found)
}

/// `s` cut wherever a line may end, which is only between clusters.
fn line_pieces(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut at = 0;
    let mut state = None;
    for cluster in graphemes(s.as_bytes()) {
        let end = at + cluster.len();
        for (i, c) in s[at..end].char_indices() {
            let (next, found) = line_step(state, c, &s[at + i + c.len_utf8()..]);
            if i == 0 && at > 0 && found != Break::No {
                out.push(&s[start..at]);
                start = at;
            }
            state = Some(next);
        }
        at = end;
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// The lines `String.wrap` has made, and the one it is filling.
#[derive(Default)]
struct Wrapped {
    lines: Vec<String>,
    line: String,
    /// The cells `line` takes, its trailing spaces with it.
    used: usize,
    /// Whether `line` holds more than spaces.
    visible: bool,
}

impl Wrapped {
    fn push(&mut self, text: &str, cells: usize) {
        self.line.push_str(text);
        self.used += cells;
    }

    fn drop_line(&mut self) {
        self.line.clear();
        self.used = 0;
        self.visible = false;
    }

    fn end_line(&mut self) {
        self.lines.push(self.line.trim_end().to_owned());
        self.drop_line();
    }
}

/// `String.wrap`: `s` in lines of at most `cells` cells, broken where UAX #14
/// allows, and inside a word only when the word alone is wider than a line.
pub(crate) fn wrap(s: &str, cells: &Int) -> Vec<String> {
    let most = usize::try_from(cells.saturated()).unwrap_or(0).max(1);
    let mut out = Wrapped::default();
    for piece in line_pieces(s) {
        let body = piece.trim_end();
        let body_width = width(body);
        if out.used + body_width > most {
            if out.visible {
                out.end_line();
            } else {
                out.drop_line();
            }
        }
        if body_width > most {
            let mut at = 0;
            for cluster in graphemes(body.as_bytes()) {
                let text = &body[at..at + cluster.len()];
                let cells = cluster_width(text);
                if out.used > 0 && out.used + cells > most {
                    out.end_line();
                }
                out.push(text, cells);
                at += cluster.len();
            }
        } else {
            out.push(body, body_width);
        }
        out.visible = out.visible || !body.is_empty();
        let tail = &piece[body.len()..];
        out.push(tail, width(tail));
        let last = piece.chars().next_back().map(line_class);
        if matches!(last, Some(Line::Bk | Line::Cr | Line::Lf | Line::Nl)) {
            out.end_line();
        }
    }
    if out.visible {
        out.end_line();
    }
    out.lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_the_sum_of_its_segments() {
        let s = "Mr. Smith can't pay 3.14 (or $5). \"Why?\" he said.\r\nשׁ\"ב 🇫🇷🇩🇪";
        for cut in [words, sentences, line_pieces] {
            assert_eq!(cut(s).concat(), s);
        }
        assert_eq!(words("can't pay 3.14"), ["can't", " ", "pay", " ", "3.14"]);
        assert_eq!(sentences("One. Two."), ["One. ", "Two."]);
        assert_eq!(line_pieces("a b-c"), ["a ", "b-", "c"]);
    }

    #[test]
    fn a_word_wider_than_a_line_breaks_inside() {
        assert_eq!(
            wrap("an elephant", &Int::from(5i64)),
            ["an", "eleph", "ant"]
        );
    }
}
