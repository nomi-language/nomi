//! As much of JSON as a file of exported cases has: its strings are ASCII with
//! no escapes, and its numbers are integers. Anything else panics. The tests
//! of `nomi-report` read their cases with it too.

#[derive(Debug, PartialEq)]
pub enum Json {
    Bool(bool),
    Int(i64),
    String(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, name: &str) -> Option<&Json> {
        let Json::Object(fields) = self else {
            panic!("not an object: {self:?}")
        };
        Some(&fields.iter().find(|(key, _)| key == name)?.1)
    }

    pub fn string(&self) -> &str {
        match self {
            Json::String(s) => s,
            _ => panic!("not a string: {self:?}"),
        }
    }

    pub fn int(&self) -> i64 {
        match self {
            Json::Int(n) => *n,
            _ => panic!("not an integer: {self:?}"),
        }
    }

    pub fn list(&self) -> &[Json] {
        match self {
            Json::List(items) => items,
            _ => panic!("not a list: {self:?}"),
        }
    }

    /// A string of 16 hexadecimal digits.
    pub fn hex(&self) -> u64 {
        u64::from_str_radix(self.string(), 16).expect("hexadecimal digits")
    }

    /// A string of base64, with its padding.
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for group in self.string().as_bytes().chunks(4) {
            let digits = group.iter().take_while(|&&b| b != b'=').count();
            let bits = group[..digits]
                .iter()
                .fold(0, |bits, &b| bits << 6 | sextet(b))
                << (6 * (4 - digits));
            out.extend_from_slice(&u32::to_be_bytes(bits)[1..digits]);
        }
        out
    }
}

fn sextet(b: u8) -> u32 {
    u32::from(match b {
        b'A'..=b'Z' => b - b'A',
        b'a'..=b'z' => b - b'a' + 26,
        b'0'..=b'9' => b - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => panic!("not base64: {b:#x}"),
    })
}

pub fn parse(text: &str) -> Json {
    let mut rest = text;
    let value = value(&mut rest);
    assert!(rest.is_empty(), "text after the value: {rest:.100}");
    value
}

fn eat(rest: &mut &str, prefix: &str) -> bool {
    let after = rest.strip_prefix(prefix);
    *rest = after.unwrap_or(rest);
    after.is_some()
}

fn value(rest: &mut &str) -> Json {
    if eat(rest, "true") {
        Json::Bool(true)
    } else if eat(rest, "false") {
        Json::Bool(false)
    } else if rest.starts_with('"') {
        Json::String(string(rest))
    } else if eat(rest, "[") {
        Json::List(items(rest, "]", value))
    } else if eat(rest, "{") {
        Json::Object(items(rest, "}", |rest| {
            let name = string(rest);
            assert!(eat(rest, ":"), "no colon at {rest:.100}");
            (name, value(rest))
        }))
    } else {
        let end = rest
            .find(|c: char| c != '-' && !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let (digits, after) = rest.split_at(end);
        let n = digits
            .parse()
            .unwrap_or_else(|e| panic!("{e} at {rest:.100}"));
        *rest = after;
        Json::Int(n)
    }
}

fn string(rest: &mut &str) -> String {
    assert!(eat(rest, "\""), "no string at {rest:.100}");
    let (s, after) = rest.split_once('"').expect("a string ends");
    assert!(s.is_ascii() && !s.contains('\\'), "an escape in {s:.100}");
    *rest = after;
    s.to_string()
}

fn items<T>(rest: &mut &str, end: &str, item: impl Fn(&mut &str) -> T) -> Vec<T> {
    let mut out = Vec::new();
    while !eat(rest, end) {
        assert!(out.is_empty() || eat(rest, ","), "no comma at {rest:.100}");
        out.push(item(rest));
    }
    out
}
