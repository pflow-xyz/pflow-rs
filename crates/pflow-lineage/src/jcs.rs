//! RFC 8785 JSON Canonicalization Scheme (JCS) over [`serde_json::Value`].
//!
//! Object members are sorted by the UTF-16 code units of their names, the
//! output has no whitespace, strings are escaped as ECMAScript's
//! `JSON.stringify` escapes them, and numbers are written as ECMAScript's
//! `Number.prototype.toString` writes them (RFC 8785 section 3.2.2.3).
//!
//! Numbers are read as IEEE 754 doubles first, as I-JSON requires: an integer
//! beyond 2^53 is written as the double it rounds to, as a JavaScript
//! implementation would. The shortest round-trip digits come from Rust's own
//! float formatting (`{:e}`), which, like ECMAScript, picks the shortest digit
//! string that reads back to the same double and, among those, the closest.

use serde_json::{Map, Value};
use std::fmt::Write as _;

/// The RFC 8785 canonical text of `value`.
pub fn canonicalize(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value);
    out
}

fn write_value(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(n) => {
            // Every serde_json number (without arbitrary_precision) has an
            // f64 view; integers past 2^53 round, as they do in JavaScript.
            let f = n.as_f64().unwrap_or(0.0);
            out.push_str(&number_to_string(f));
        }
        Value::String(s) => write_string(out, s),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(out, item);
            }
            out.push(']');
        }
        Value::Object(map) => write_object(out, map),
    }
}

fn write_object(out: &mut String, map: &Map<String, Value>) {
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    out.push('{');
    for (i, key) in keys.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_string(out, key);
        out.push(':');
        write_value(out, &map[key.as_str()]);
    }
    out.push('}');
}

/// A JSON string as ECMAScript's `JSON.stringify` writes it: `"` and `\`
/// escaped, the five short escapes (`\b \f \n \r \t`), every other control
/// character below U+0020 as `\u00xx` (lowercase hex), everything else
/// (U+007F, non-ASCII, U+2028) as itself.
fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// ECMAScript `Number::toString(x)` for a finite double (ECMA-262, 6.1.6.1.20).
pub(crate) fn number_to_string(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        // -0 is written "0". JSON has no NaN or infinities; a Value never
        // holds one.
        return "0".to_string();
    }
    if x < 0.0 {
        return format!("-{}", number_to_string(-x));
    }
    // Shortest round-trip digits: "d.ddddde<exp>" or "de<exp>".
    let sci = format!("{x:e}");
    let (mantissa, exp) = sci.split_once('e').expect("LowerExp writes an exponent");
    let exp: i32 = exp.parse().expect("LowerExp writes an integer exponent");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    // x = 0.digits * 10^n, i.e. s * 10^(n-k).
    let n = exp + 1;
    if k <= n && n <= 21 {
        let mut s = digits;
        s.extend(std::iter::repeat_n('0', (n - k) as usize));
        s
    } else if 0 < n && n <= 21 {
        let (int, frac) = digits.split_at(n as usize);
        format!("{int}.{frac}")
    } else if -6 < n && n <= 0 {
        format!("0.{}{}", "0".repeat((-n) as usize), digits)
    } else {
        let e = n - 1;
        let sign = if e < 0 { '-' } else { '+' };
        let (first, rest) = digits.split_at(1);
        if rest.is_empty() {
            format!("{first}e{sign}{}", e.abs())
        } else {
            format!("{first}.{rest}e{sign}{}", e.abs())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_as_ecmascript_writes_them() {
        let cases: &[(f64, &str)] = &[
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (-1.0, "-1"),
            (4.5, "4.5"),
            (0.002, "0.002"),
            (1e-6, "0.000001"),
            (1e-7, "1e-7"),
            (1e20, "100000000000000000000"),
            (1e21, "1e+21"),
            (1e30, "1e+30"),
            (1e-27, "1e-27"),
            (333333333.3333333, "333333333.3333333"),
            (1.5e300, "1.5e+300"),
            (-1.25e-10, "-1.25e-10"),
            (9007199254740992.0, "9007199254740992"),
            (5e-324, "5e-324"),
            (1.7976931348623157e308, "1.7976931348623157e+308"),
            (0.1, "0.1"),
            (123456789012345680000.0, "123456789012345680000"),
        ];
        for (x, want) in cases {
            assert_eq!(number_to_string(*x), *want, "{x:e}");
        }
    }

    #[test]
    fn integers_past_2_pow_53_round_as_doubles() {
        // 2^53 + 1 is not a double; JavaScript reads it as 2^53.
        let v: Value = serde_json::from_str("9007199254740993").unwrap();
        assert_eq!(canonicalize(&v), "9007199254740992");
        let v: Value = serde_json::from_str("-42").unwrap();
        assert_eq!(canonicalize(&v), "-42");
    }

    #[test]
    fn keys_sort_by_utf16_code_units() {
        // RFC 8785 section 3.2.3's example. U+1F600 is the surrogate pair
        // D83D DE00, so it sorts before U+FB33 in UTF-16, though after it by
        // code point.
        let v = json!({
            "\u{20ac}": "Euro Sign",
            "\r": "Carriage Return",
            "\u{fb33}": "Hebrew Letter Dalet With Dagesh",
            "1": "One",
            "\u{1f600}": "Emoji: Grinning Face",
            "\u{80}": "Control",
            "\u{f6}": "Latin Small Letter O With Diaeresis"
        });
        let want = "{\"\\r\":\"Carriage Return\",\"1\":\"One\",\"\u{80}\":\"Control\",\
                    \"\u{f6}\":\"Latin Small Letter O With Diaeresis\",\
                    \"\u{20ac}\":\"Euro Sign\",\"\u{1f600}\":\"Emoji: Grinning Face\",\
                    \"\u{fb33}\":\"Hebrew Letter Dalet With Dagesh\"}";
        assert_eq!(canonicalize(&v), want);
    }

    #[test]
    fn non_bmp_key_sorts_before_high_bmp_key() {
        let v = json!({"\u{ffff}": 1, "\u{10000}": 2});
        assert_eq!(canonicalize(&v), "{\"\u{10000}\":2,\"\u{ffff}\":1}");
    }

    #[test]
    fn strings_escape_as_json_stringify() {
        let v = json!("a\"b\\c\n\r\t\u{8}\u{c}\u{1}\u{1f}\u{7f}\u{2028}é😀/");
        assert_eq!(
            canonicalize(&v),
            "\"a\\\"b\\\\c\\n\\r\\t\\b\\f\\u0001\\u001f\u{7f}\u{2028}é😀/\""
        );
    }

    #[test]
    fn nested_values_are_compact_and_ordered() {
        let v = json!({"b": [1, {"z": null, "a": true}], "a": "x", "c": 1.5});
        assert_eq!(
            canonicalize(&v),
            "{\"a\":\"x\",\"b\":[1,{\"a\":true,\"z\":null}],\"c\":1.5}"
        );
    }
}
