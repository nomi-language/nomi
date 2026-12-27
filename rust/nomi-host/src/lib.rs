//! The host functions of std's `strings`, `int`, `float`, `decimal`,
//! `code_points`, `bytes`, `duration`, `angle`, `calendar`, `json`,
//! `random`, `currency` and `url/host`: the functions a Nomi signature names
//! and the engine answers, without the engine.
//!
//! [`find`] is the one lookup, by a function's printed name. A [`HostFn`] is
//! given its arguments and answers a value or a fault. It reaches no machine,
//! runs no Nomi code and does no input or output. What each answers is what
//! the Go function its name is bound to answers
//! (internal/stdlibbindings/bindings.go), which `tests/cases.rs` checks
//! against answers the Go functions wrote. A function `find` does not have is
//! one the engine does not run yet: those that read locale data or the time
//! zones' rules, those on a value only a host holds, and those with an
//! effect.
//!
//! Many of them are in `nomi-num` and `nomi-text`. The rest are here:
//! `bytes`, `duration`, `calendar` and its `pattern`s, `json`, `random`,
//! `url`, the plain parts of `text`, and the Unicode algorithms `segment`,
//! `width` and `normalize`, whose tables are generated. `value` reads
//! arguments and makes answers.
//!
//! Hashes are keyed by [`nomi_rt::hash_key`], the one key of the process, so
//! `String.hash` answers what a Map hashes that String to.

mod bytes;
mod calendar;
mod duration;
mod hash;
mod json;
mod normalize;
mod pattern;
mod random;
mod segment;
#[rustfmt::skip]
mod tables;
mod text;
mod url;
mod value;
mod width;

use nomi_num::{float, math, trig, Decimal, Fault, Int};
use nomi_rt::{Bytes, Halt, Value};
use nomi_text::{codepoint, grapheme, literal};

use calendar::{Date, Naive, Offset, Time};
use value::{Arg, Outcome};

/// A host function: its arguments in, its result or a fault out.
pub type HostFn = fn(&[Value]) -> Result<Value, Halt>;

/// The host function a call names, as std's image prints it.
pub fn find(name: &str) -> Option<HostFn> {
    let host: HostFn = match name {
        "strings.String.contained_in?" => |a| two(a, |needle: &str, s: &str| s.contains(needle)),
        "strings.String.prefix_of?" => |a| two(a, |prefix: &str, s: &str| s.starts_with(prefix)),
        "strings.String.suffix_of?" => |a| two(a, |suffix: &str, s: &str| s.ends_with(suffix)),
        "strings.String.find_all_in" => |a| two(a, text::find_all),
        "strings.String.uppercase" => |a| one(a, text::uppercase),
        "strings.String.lowercase" => |a| one(a, text::lowercase),
        "strings.String.upper?" => |a| one(a, |s| text::all_cased(s, codepoint::is_upper)),
        "strings.String.lower?" => |a| one(a, |s| text::all_cased(s, codepoint::is_lower)),
        "strings.String.replace_in" => |a| three(a, |old: &str, s: &str, new| s.replace(old, new)),
        "strings.String.trim" => |a| one(a, str::trim),
        "strings.String.hash" => |a| one(a, |s: &str| hash::octets(s.as_bytes())),
        "strings.string_compare" => |a| two(a, |s: &str, t| s.cmp(t) as i64),
        "strings.String.to_int" => |a| one(a, Int::parse_trimmed),
        "strings.String.to_float" => |a| one(a, float::parse_float),
        "strings.String.to_decimal" => |a| one(a, Decimal::parse),
        "strings.String.split_in" => |a| two(a, text::split),
        "strings.String.words" => |a| one(a, |s: &str| s.split_whitespace().collect::<Vec<_>>()),
        "strings.String.lines" => |a| one(a, |s: &str| s.lines().collect::<Vec<_>>()),
        "strings.String.word_segments" => |a| one(a, segment::words),
        "strings.String.sentences" => |a| one(a, segment::sentences),
        "strings.String.display_width" => |a| one(a, width::width),
        "strings.String.wrap" => |a| two(a, segment::wrap),
        "strings.String.length" => |a| one(a, |s: &str| grapheme::length(s.as_bytes())),
        "strings.String.slice" => |a| three(a, text::slice),
        "strings.String.reverse" => |a| one(a, text::reverse),
        "strings.String.to_bytes" => |a| one(a, |s: &str| Bytes::from(s.as_bytes())),
        "strings.String.to_codepoints" => |a| one(a, |s: &str| s.chars().collect::<Vec<_>>()),
        "strings.String.repeat" => |a| two(a, text::repeat),
        "strings.String.normalize" => |a| two(a, normalize::normalize),
        "strings.String.to_literal" => |a| one(a, |s: &str| literal::string_literal(s.as_bytes())),

        "int.Int.to_byte" => |a| one(a, |n: &Int| u8::try_from(n.as_i64()?).ok()),
        "int.Int.to_codepoint" => |a| one(a, |n: &Int| codepoint::from_int(n.saturated())),
        "int.Int.to_string" => |a| one(a, Int::to_string),
        "int.Int.to_float" => |a| one(a, Int::to_f64),
        "int.Int.to_decimal" => |a| one(a, |n: &Int| Decimal::new(n.clone(), 0)),
        "int.Int.wrapping_add" => |a| two(a, Int::wrapping_add),
        "int.Int.wrapping_sub" => |a| two(a, Int::wrapping_sub),
        "int.Int.wrapping_mul" => |a| two(a, Int::wrapping_mul),
        "int.Int.wrapping_add_32" => |a| two(a, Int::wrapping_add_32),
        "int.Int.wrapping_sub_32" => |a| two(a, Int::wrapping_sub_32),
        "int.Int.wrapping_mul_32" => |a| two(a, Int::wrapping_mul_32),
        "int.Int.rotate_left_32" => |a| two(a, Int::rotate_left_32),
        "int.Int.rotate_left_64" => |a| two(a, Int::rotate_left_64),
        "int.Int.leading_zeros_32" => |a| one(a, Int::leading_zeros_32),
        "int.Int.leading_zeros_64" => |a| one(a, Int::leading_zeros_64),
        "int.Int.trailing_zeros_32" => |a| one(a, Int::trailing_zeros_32),
        "int.Int.trailing_zeros_64" => |a| one(a, Int::trailing_zeros_64),
        "int.Int.swap_bytes_16" => |a| one(a, Int::swap_bytes_16),
        "int.Int.swap_bytes_32" => |a| one(a, Int::swap_bytes_32),
        "int.Int.swap_bytes_64" => |a| one(a, Int::swap_bytes_64),
        "int.Int.wrap_signed" => |a| two(a, Int::wrap_signed),
        "int.Int.bit_count" => |a| one(a, Int::bit_count),
        "int.Int.bit_length" => |a| one(a, Int::bit_length),
        "int.Int.pow" => |a| two(a, Int::pow),
        "int.Int.sqrt" => |a| one(a, Int::sqrt),
        "int.Int.gcd" => |a| two(a, Int::gcd),
        "int.Int.lcm" => |a| two(a, Int::lcm),
        "int.int_to_digits" => |a| two(a, Int::to_digits),
        "int.int_from_digits" => |a| two(a, int_from_digits),

        "float.Float.to_string" => |a| one(a, float::format_float),
        "float.Float.nan" => |a| none(a, float::NAN),
        "float.Float.positive_infinity" => |a| none(a, f64::INFINITY),
        "float.Float.negative_infinity" => |a| none(a, f64::NEG_INFINITY),
        "float.Float.nan?" => |a| one(a, f64::is_nan),
        "float.float_round" => |a| three(a, float::round),
        "float.Float.floor" => |a| one(a, f64::floor),
        "float.Float.ceil" => |a| one(a, f64::ceil),
        "float.Float.trunc" => |a| one(a, f64::trunc),
        "float.Float.to_int" => |a| one(a, float::to_int),
        "float.Float.to_decimal" => |a| three(a, Decimal::from_f64),
        "float.Float.to_bits" => |a| one(a, |x: f64| x.to_bits() as i64),
        "float.Float.from_bits" => |a| one(a, float::from_bits),
        "float.Float.to_bits_32" => |a| one(a, float::to_bits_32),
        "float.Float.from_bits_32" => |a| one(a, float::from_bits_32),
        "float.Float.sqrt" => |a| one(a, math::sqrt),
        "float.Float.exp" => |a| one(a, math::exp),
        "float.Float.log" => |a| one(a, math::log),
        "float.Float.log2" => |a| one(a, math::log2),
        "float.Float.log10" => |a| one(a, math::log10),
        "float.Float.pow" => |a| two(a, math::pow),
        "float.Float.hypot" => |a| two(a, math::hypot),

        "decimal.Decimal.to_string" => |a| one(a, Decimal::to_string),
        "decimal.Decimal.equal?" => |a| two(a, Decimal::equals),
        "decimal.Decimal.hash" => |a| one(a, hash::decimal),
        "decimal.Decimal.compare" => |a| two(a, Decimal::compare),
        "decimal.Decimal.to_int" => |a| one(a, Decimal::to_int),
        "decimal.Decimal.to_float" => |a| one(a, Decimal::to_f64),
        "decimal.Decimal.divide" => |a| four(a, Decimal::divide),
        "decimal.Decimal.divide_exact" => |a| two(a, Decimal::divide_exact),
        "decimal.Decimal.round" => |a| three(a, Decimal::round),
        "decimal.Decimal.round_exact" => |a| two(a, Decimal::round_exact),
        "decimal.Decimal.pow" => |a| two(a, Decimal::pow),
        "decimal.Decimal.sqrt" => |a| three(a, Decimal::sqrt),
        "decimal.Decimal.sqrt_exact" => |a| two(a, Decimal::sqrt_exact),
        "decimal.Decimal.normalize" => |a| one(a, Decimal::normalize),
        "decimal.Decimal.scale" => |a| one(a, |d: &Decimal| i64::from(d.scale())),

        "code_points.Codepoint.to_string" => |a| one(a, String::from as fn(char) -> String),
        "code_points.Codepoint.letter?" => |a| one(a, codepoint::is_letter),
        "code_points.Codepoint.whitespace?" => |a| one(a, codepoint::is_white_space),
        "code_points.Codepoint.upper?" => |a| one(a, codepoint::is_upper),
        "code_points.Codepoint.lower?" => |a| one(a, codepoint::is_lower),
        "code_points.Codepoint.title?" => |a| one(a, codepoint::is_title),
        "code_points.Codepoint.mark?" => |a| one(a, codepoint::is_mark),
        "code_points.Codepoint.number?" => |a| one(a, codepoint::is_number),
        "code_points.Codepoint.punctuation?" => |a| one(a, codepoint::is_punctuation),
        "code_points.Codepoint.symbol?" => |a| one(a, codepoint::is_symbol),
        "code_points.Codepoint.separator?" => |a| one(a, codepoint::is_separator),
        "code_points.Codepoint.control?" => |a| one(a, codepoint::is_control),

        "bytes.Byte.to_int" => |a| one(a, |b: u8| i64::from(b)),
        "bytes.Byte.wrapping_shift_left" => |a| two(a, bytes::shift_left),
        "bytes.Byte.wrapping_shift_right" => |a| two(a, bytes::shift_right),
        "bytes.Bytes.length" => |a| one(a, <[u8]>::len),
        "bytes.Bytes.get" => |a| two(a, bytes::get),
        "bytes.Bytes.slice" => |a| three(a, bytes::slice),
        "bytes.Bytes.concat" => |a| two(a, bytes::concat),
        "bytes.Bytes.concat_all" => |a| one(a, bytes::concat_all),
        "bytes.Bytes.to_list" => |a| one(a, <[u8]>::to_vec),
        "bytes.Bytes.from_list" => |a| one(a, bytes::from_list),
        "bytes.Bytes.to_string" => |a| one(a, bytes::to_string),
        "bytes.Bytes.to_string_lossy" => {
            |a| one(a, |data| String::from_utf8_lossy(data).into_owned())
        }
        "bytes.Bytes.valid_utf8_length" => |a| one(a, bytes::valid_length),
        "bytes.Bytes.code_point_at" => |a| two(a, bytes::code_point_at),
        "bytes.Bytes.hash" => |a| one(a, hash::octets),
        "bytes.bytes_compare" => |a| two(a, |s: &[u8], t| s.cmp(t) as i64),
        "bytes.Bytes.contains?" => |a| two(a, |data: &[u8], b: u8| data.contains(&b)),
        "bytes.Bytes.contains_bytes?" => |a| two(a, bytes::contains),
        "bytes.Bytes.starts_with?" => {
            |a| two(a, |data: &[u8], prefix: &[u8]| data.starts_with(prefix))
        }
        "bytes.Bytes.ends_with?" => |a| two(a, |data: &[u8], suffix: &[u8]| data.ends_with(suffix)),
        "bytes.index_of_from" => |a| four(a, bytes::index_of),
        "bytes.index_of_byte_from" => |a| four(a, bytes::index_of_byte),
        "bytes.index_of_any_from" => |a| four(a, bytes::index_of_any),
        "bytes.index_of_none_from" => |a| four(a, bytes::index_of_none),
        "bytes.Bytes.last_index_of" => |a| two(a, bytes::last_index_of),
        "bytes.Bytes.last_index_of_byte" => |a| two(a, bytes::last_index_of_byte),
        "bytes.Bytes.last_index_of_any" => |a| two(a, bytes::last_index_of_any),
        "bytes.Bytes.last_index_of_none" => |a| two(a, bytes::last_index_of_none),
        "bytes.Bytes.split" => |a| two(a, bytes::split),
        "bytes.Bytes.count" => |a| two(a, bytes::count),
        "bytes.Bytes.xor" => |a| two(a, bytes::xor),
        "bytes.Bytes.xor_repeating" => |a| two(a, bytes::xor_repeating),
        "bytes.Bytes.uvarint_at" => |a| two(a, bytes::uvarint_at),
        "bytes.Bytes.varint_at" => |a| two(a, bytes::varint_at),
        "bytes.Bytes.fill" => |a| two(a, bytes::fill),
        "bytes.Bytes.reverse" => |a| one(a, bytes::reverse),
        "bytes.Bytes.uint8_at" => |a| {
            two(a, |d, at| {
                bytes::read::<1, _, i64>(d, at, u8::from_be_bytes)
            })
        },
        "bytes.Bytes.int8_at" => |a| {
            two(a, |d, at| {
                bytes::read::<1, _, i64>(d, at, i8::from_be_bytes)
            })
        },
        "bytes.Bytes.uint16_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<2, _, i64>(d, at, u16::from_be_bytes)
            })
        },
        "bytes.Bytes.uint16_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<2, _, i64>(d, at, u16::from_le_bytes)
            })
        },
        "bytes.Bytes.int16_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<2, _, i64>(d, at, i16::from_be_bytes)
            })
        },
        "bytes.Bytes.int16_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<2, _, i64>(d, at, i16::from_le_bytes)
            })
        },
        "bytes.Bytes.uint32_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<4, _, i64>(d, at, u32::from_be_bytes)
            })
        },
        "bytes.Bytes.uint32_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<4, _, i64>(d, at, u32::from_le_bytes)
            })
        },
        "bytes.Bytes.int32_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<4, _, i64>(d, at, i32::from_be_bytes)
            })
        },
        "bytes.Bytes.int32_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<4, _, i64>(d, at, i32::from_le_bytes)
            })
        },
        "bytes.Bytes.uint64_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<8, _, Int>(d, at, u64::from_be_bytes)
            })
        },
        "bytes.Bytes.uint64_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<8, _, Int>(d, at, u64::from_le_bytes)
            })
        },
        "bytes.Bytes.int64_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<8, _, i64>(d, at, i64::from_be_bytes)
            })
        },
        "bytes.Bytes.int64_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<8, _, i64>(d, at, i64::from_le_bytes)
            })
        },
        "bytes.Bytes.float32_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<4, _, f64>(d, at, f32::from_be_bytes)
            })
        },
        "bytes.Bytes.float32_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<4, _, f64>(d, at, f32::from_le_bytes)
            })
        },
        "bytes.Bytes.float64_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<8, _, f64>(d, at, f64::from_be_bytes)
            })
        },
        "bytes.Bytes.float64_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<8, _, f64>(d, at, f64::from_le_bytes)
            })
        },

        "duration.render_nanos" => |a| one(a, duration::render),

        "angle.sine" => |a| one(a, trig::sin),
        "angle.cosine" => |a| one(a, trig::cos),
        "angle.tangent" => |a| one(a, trig::tan),
        "angle.arcsine" => |a| one(a, trig::asin),
        "angle.arccosine" => |a| one(a, trig::acos),
        "angle.arctangent" => |a| one(a, trig::atan),
        "angle.arctangent2" => |a| two(a, trig::atan2),

        "Date.days_between" => |a| two(a, calendar::days_between),
        "Date.to_string" => |a| one(a, |d: Date| d.to_string()),
        "Time.to_string" => |a| one(a, |t: Time| t.to_string()),
        "NaiveDateTime.to_string" => |a| one(a, |n: Naive| n.to_string()),
        "NaiveDateTime.to_date" => |a| one(a, |n: Naive| n.date),
        "NaiveDateTime.to_time" => |a| one(a, |n: Naive| n.time),
        "OffsetDateTime.to_string" => |a| one(a, |o: Offset| o.to_string()),
        "OffsetDateTime.to_naive" => |a| one(a, |o: Offset| o.wall()),
        "OffsetDateTime.year" => |a| one(a, |o: Offset| o.wall().date.year),
        "OffsetDateTime.month" => |a| one(a, |o: Offset| o.wall().date.month),
        "OffsetDateTime.day" => |a| one(a, |o: Offset| o.wall().date.day),
        "OffsetDateTime.hour" => |a| one(a, |o: Offset| o.wall().time.hour),
        "OffsetDateTime.minute" => |a| one(a, |o: Offset| o.wall().time.minute),
        "OffsetDateTime.second" => |a| one(a, |o: Offset| o.wall().time.second),
        "OffsetDateTime.nanosecond" => |a| one(a, |o: Offset| o.wall().time.nanosecond),
        "calendar.date_new_raw" => |a| three(a, calendar::new_date),
        "calendar.date_parse_raw" => |a| one(a, calendar::parse_date),
        "calendar.date_parse_pattern" => |a| two(a, pattern::read_date),
        "calendar.date_add_years" => |a| two(a, calendar::date_add_years),
        "calendar.date_add_months" => |a| two(a, calendar::date_add_months),
        "calendar.date_add_days" => |a| two(a, calendar::date_add_days),
        "calendar.time_parse_raw" => |a| one(a, calendar::parse_time),
        "calendar.time_parse_pattern" => |a| two(a, pattern::read_time),
        "calendar.time_add_nanos" => |a| two(a, calendar::time_add_nanos),
        "calendar.naive_new_exact_raw" => |a| all(a, calendar::new_naive),
        "calendar.naive_parse_raw" => |a| one(a, calendar::parse_naive),
        "calendar.naive_parse_pattern" => |a| two(a, pattern::read_naive),
        "calendar.naive_between_nanos" => |a| two(a, calendar::naive_between),
        "calendar.naive_add_years" => |a| two(a, calendar::naive_add_years),
        "calendar.naive_add_months" => |a| two(a, calendar::naive_add_months),
        "calendar.naive_add_days" => |a| two(a, calendar::naive_add_days),
        "calendar.naive_add_nanos" => |a| two(a, calendar::naive_add_nanos),
        "calendar.offset_parse_raw" => |a| one(a, calendar::parse_offset),
        "calendar.offset_with_offset_raw" => |a| two(a, calendar::with_offset),
        "calendar.offset_from_instant_nanos" => |a| two(a, calendar::from_instant),
        "calendar.offset_add_years" => |a| two(a, calendar::offset_add_years),
        "calendar.offset_add_months" => |a| two(a, calendar::offset_add_months),
        "calendar.offset_add_nanos" => |a| two(a, calendar::offset_add_nanos),
        "calendar.zoned_add_nanos" => |a| two(a, calendar::zoned_add_nanos),
        "calendar.civil_format_pattern" => |a| three(a, pattern::write),
        "calendar.pattern_check" => |a| two(a, pattern::check_pattern),
        "calendar.fields_check" => |a| two(a, pattern::check_skeleton),

        "json.Json.decode" => |a| one(a, json::decode),
        "json.Json.encode" => |a| one(a, json::encode),

        "random.between_state" => |a| three(a, random::between),
        "random.unit_float_state" => |a| one(a, random::unit_float),

        "currency.currency_code_of" => |a| {
            one(a, |s: &str| {
                s.split(':').next().unwrap_or_default().to_owned()
            })
        },

        "url/host.escape_query" => |a| one(a, url::escape_query),
        "url/host.unescape_query" => |a| one(a, url::unescape_query),
        "url/host.escape_path_segment" => |a| one(a, url::escape_segment),
        "url/host.unescape_path_segment" => |a| one(a, url::unescape_segment),
        "url/host.escape_fragment" => |a| one(a, url::escape_fragment),
        "url/host.parse_parts" => |a| two(a, url::parse),
        "url/host.format_parts" => |a| one(a, url::format),
        "url/host.redacted_parts" => |a| one(a, url::redacted),
        "url/host.escaped_path_parts" => |a| one(a, url::escaped_path),
        "url/host.escaped_fragment_parts" => |a| one(a, url::escaped_fragment),
        "url/host.request_uri_parts" => |a| one(a, url::request_uri),
        "url/host.hostname_parts" => |a| one(a, url::hostname),
        "url/host.port_parts" => |a| one(a, url::port),
        "url/host.resolve_parts" => |a| two(a, url::resolve),
        "url/host.join_path_parts" => |a| two(a, url::join),
        "url/host.query_pairs" => |a| one(a, url::query_pairs),
        "url/host.query_error" => |a| one(a, url::query_error),
        "url/host.query_encode" => |a| one(a, url::query_encode),
        _ => return None,
    };
    Some(host)
}

fn none<R: Outcome>(args: &[Value], answer: R) -> Result<Value, Halt> {
    match args {
        [] => answer.outcome(),
        _ => Err(refused(args)),
    }
}

fn one<'a, A, R>(args: &'a [Value], f: impl FnOnce(A) -> R) -> Result<Value, Halt>
where
    A: Arg<'a>,
    R: Outcome,
{
    let read = || match args {
        [a] => Some(A::read(a)?),
        _ => None,
    };
    f(read().ok_or_else(|| refused(args))?).outcome()
}

fn two<'a, A, B, R>(args: &'a [Value], f: impl FnOnce(A, B) -> R) -> Result<Value, Halt>
where
    A: Arg<'a>,
    B: Arg<'a>,
    R: Outcome,
{
    let read = || match args {
        [a, b] => Some((A::read(a)?, B::read(b)?)),
        _ => None,
    };
    let (a, b) = read().ok_or_else(|| refused(args))?;
    f(a, b).outcome()
}

fn three<'a, A, B, C, R>(args: &'a [Value], f: impl FnOnce(A, B, C) -> R) -> Result<Value, Halt>
where
    A: Arg<'a>,
    B: Arg<'a>,
    C: Arg<'a>,
    R: Outcome,
{
    let read = || match args {
        [a, b, c] => Some((A::read(a)?, B::read(b)?, C::read(c)?)),
        _ => None,
    };
    let (a, b, c) = read().ok_or_else(|| refused(args))?;
    f(a, b, c).outcome()
}

fn four<'a, A, B, C, D, R>(
    args: &'a [Value],
    f: impl FnOnce(A, B, C, D) -> R,
) -> Result<Value, Halt>
where
    A: Arg<'a>,
    B: Arg<'a>,
    C: Arg<'a>,
    D: Arg<'a>,
    R: Outcome,
{
    let read = || match args {
        [a, b, c, d] => Some((A::read(a)?, B::read(b)?, C::read(c)?, D::read(d)?)),
        _ => None,
    };
    let (a, b, c, d) = read().ok_or_else(|| refused(args))?;
    f(a, b, c, d).outcome()
}

/// A function of `N` arguments of one type.
fn all<'a, A, R, const N: usize>(
    args: &'a [Value],
    f: impl FnOnce([A; N]) -> R,
) -> Result<Value, Halt>
where
    A: Arg<'a>,
    R: Outcome,
{
    let read: Option<Vec<A>> = args.iter().map(A::read).collect();
    let read = read.and_then(|args| args.try_into().ok());
    f(read.ok_or_else(|| refused(args))?).outcome()
}

/// The checker lets no program call a host function with other arguments.
fn refused(args: &[Value]) -> Halt {
    Halt::malformed(format!("a host function called with {args:?}"))
}

fn int_from_digits(digits: Vec<&Int>, base: &Int) -> Result<Option<Int>, Fault> {
    let digits: Vec<Int> = digits.into_iter().cloned().collect();
    Int::from_digits(&digits, base)
}

/// The row of a table of ranges that holds `c`: its first code point and what
/// the table says of it. A table is sorted, and a range holds its last code
/// point.
fn find_range<T: Copy>(table: &[(u32, u32, T)], c: char) -> Option<(u32, T)> {
    let c = u32::from(c);
    let at = table.partition_point(|&(_, last, _)| last < c);
    let &(first, _, found) = table.get(at)?;
    (first <= c).then_some((first, found))
}

/// What a table of ranges says of `c`.
fn class<T: Copy>(table: &[(u32, u32, T)], c: char) -> Option<T> {
    find_range(table, c).map(|(_, found)| found)
}
