//! Smart paste (DESIGN §2): reads a price such as `€45.99`, `¥1,200`,
//! `45,99 EUR`, `HK$300`, `US$ 12`, `1.234,56 €`, `£1.2k` or `300 hkd` into
//! a currency and an amount.
//!
//! - The currency is an ISO code (any case), a symbol (`€`, `HK$`, `kr`), or a
//!   common Chinese name (`港币`), before or after the number. Ambiguous
//!   symbols are resolved against the user's list, see [`resolve_currency`].
//! - Both decimal conventions are read, by the rules of [`crate::number`].
//!   A single `.` or `,` before exactly three digits (`1,200`, `1.200`)
//!   groups thousands in a price with a currency, which has two decimals at
//!   most; a currency with three (`KWD 1.200`) and a bare number follow the
//!   user's number style.
//! - `k` and `m` multiply by a thousand and a million (`£1.2k`).
//!
//! Plain Rust without GPUI.

use rust_decimal::Decimal;

use crate::money::{self, NumberStyle};
use crate::number::{self, Lone, Reading};

/// A parsed price. `code` is `None` when the text is just a number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Price {
    pub code: Option<String>,
    pub amount: Decimal,
}

/// Longer clipboard contents are prose, not a price.
const MAX_LEN: usize = 48;

/// Currencies written with a bare `$`.
const DOLLARS: [&str; 30] = [
    "USD", "CAD", "AUD", "NZD", "HKD", "SGD", "TWD", "MXN", "ARS", "CLP", "COP", "UYU", "BSD",
    "BBD", "BZD", "BMD", "BND", "FJD", "GYD", "JMD", "LRD", "NAD", "SBD", "SRD", "TTD", "XCD",
    "KYD", "DOP", "CUP", "TOP",
];
/// Currencies written with a bare `¥`.
const YENS: [&str; 2] = ["JPY", "CNY"];
/// Currencies written with a bare `kr`.
const KRONER: [&str; 4] = ["SEK", "NOK", "DKK", "ISK"];

/// Reads pasted `text` as a price. `list` is the user's currencies, anchor
/// first; it decides ambiguous symbols. `style` is the user's number style.
pub fn parse_price(text: &str, list: &[String], style: NumberStyle) -> Option<Price> {
    read_price(text, list, |number, code, scaled| {
        // A price has at most as many decimals as its currency.
        let priced = code.is_some_and(|code| money::minor_units(code) < 3);
        let lone = if priced && !scaled {
            Lone::Thousands
        } else {
            Lone::ByStyle
        };
        Some(number::read(number, style, lone, Reading::Whole)?.value)
    })
}

/// Reads a price typed into the palette (`50 gbp`): like [`parse_price`],
/// but `1.200` always follows the user's number style, as it does in the
/// amount field.
pub(crate) fn parse_typed(text: &str, list: &[String], style: NumberStyle) -> Option<Price> {
    read_price(text, list, |number, _, _| {
        Some(number::read(number, style, Lone::ByStyle, Reading::Typed)?.value)
    })
}

/// Splits `text` into a currency and a number, which `read` turns into a
/// value, given the currency and whether `k` or `m` follows the number.
fn read_price(
    text: &str,
    list: &[String],
    read: impl Fn(&str, Option<&str>, bool) -> Option<Decimal>,
) -> Option<Price> {
    let text = normalize(text)?;
    let start = number_start(&text)?;
    let (prefix, rest) = text.split_at(start);
    let (number, multiplier, suffix) = split_number(rest);

    let (prefix, suffix) = (prefix.trim(), suffix.trim());
    let code = match (prefix.is_empty(), suffix.is_empty()) {
        (true, true) => None,
        (false, true) => Some(resolve_currency(prefix, list)?),
        (true, false) => Some(resolve_currency(suffix, list)?),
        // `$12 USD`: both must agree.
        (false, false) => {
            let before = resolve_currency(prefix, list)?;
            if resolve_currency(suffix, list)? != before {
                return None;
            }
            Some(before)
        }
    };
    let mut amount = read(number, code.as_deref(), multiplier.is_some())?;
    if let Some(multiplier) = multiplier {
        amount = amount.checked_mul(multiplier)?;
    }
    Some(Price {
        code,
        amount: amount.normalize(),
    })
}

/// Where the number starts: its first digit, or the decimal point before it
/// (`.99`, `€ .50`) when that is not the end of the currency (`Fr.12`).
fn number_start(text: &str) -> Option<usize> {
    let digit = text.find(|c: char| c.is_ascii_digit())?;
    let before = &text[..digit];
    match before.strip_suffix(['.', ',']) {
        Some(rest) if !rest.ends_with(char::is_alphabetic) => Some(digit - 1),
        _ => Some(digit),
    }
}

/// One line, with the various spaces and full-width forms made plain.
fn normalize(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains(['\n', '\r']) || text.chars().count() > MAX_LEN {
        return None;
    }
    Some(
        number::half_width(text)
            .chars()
            .map(|c| match c {
                '\u{a0}' | '\u{202f}' | '\u{2009}' | '\u{2007}' => ' ',
                '’' => '\'',
                c => c,
            })
            .collect(),
    )
}

/// Splits `digits[seps digits]… [k|m] rest` off the start of `text`, which
/// starts with a digit or a decimal point. A separator only counts when a
/// digit follows it, and `k`/`m` only when no letter follows (`5mxn` is
/// 5 MXN).
fn split_number(text: &str) -> (&str, Option<Decimal>, &str) {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut end = 0;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].1;
        if c.is_ascii_digit() {
            i += 1;
            end = i;
        } else if matches!(c, '.' | ',' | '\'' | ' ')
            && chars.get(i + 1).is_some_and(|(_, n)| n.is_ascii_digit())
        {
            i += 1;
        } else {
            break;
        }
    }
    let byte = |ix: usize| chars.get(ix).map_or(text.len(), |(b, _)| *b);
    let number = &text[..byte(end)];
    let mut rest = &text[byte(end)..];
    let mut multiplier = None;
    let mut it = rest.chars();
    if let Some(c) = it.next()
        && !it.next().is_some_and(char::is_alphabetic)
    {
        multiplier = match c {
            'k' | 'K' => Some(Decimal::from(1_000)),
            'm' | 'M' => Some(Decimal::from(1_000_000)),
            _ => None,
        };
        if multiplier.is_some() {
            rest = &rest[1..];
        }
    }
    (number, multiplier, rest)
}

/// The ISO code for a currency token: a code in any case (`hkd`), a symbol
/// (`€`, `HK$`, `kr.`) or a Chinese name (`港币`). Ambiguous symbols use the
/// user's `list` (anchor first):
/// - `$` is the anchor when it is a dollar, else the list's one dollar when
///   it has exactly one and no USD, else USD;
/// - `¥` is JPY or CNY, whichever is the anchor or comes first in the list,
///   else JPY;
/// - `kr` is SEK, NOK, DKK or ISK the same way, else SEK.
pub(crate) fn resolve_currency(token: &str, list: &[String]) -> Option<String> {
    let token = token.trim();
    if token.len() == 3 && token.chars().all(|c| c.is_ascii_alphabetic()) {
        let code = token.to_ascii_uppercase();
        if money::is_regular_currency(&code) || list.contains(&code) {
            return Some(code);
        }
    }
    if let Some(code) = money::code_for_zh_name(token) {
        return Some(code.to_string());
    }
    let lower = token.to_lowercase();
    let key = lower.trim_end_matches('.');
    let code = match key {
        "$" => return Some(pick_dollar(list)),
        "¥" => return Some(pick(&YENS, list)),
        "kr" => return Some(pick(&KRONER, list)),
        "us$" | "u$s" => "USD",
        "hk$" => "HKD",
        "c$" | "ca$" | "can$" => "CAD",
        "a$" | "au$" => "AUD",
        "nz$" => "NZD",
        "s$" | "sg$" => "SGD",
        "nt$" => "TWD",
        "mx$" => "MXN",
        "r$" => "BRL",
        "€" => "EUR",
        "£" => "GBP",
        "jp¥" | "円" => "JPY",
        "cn¥" | "rmb" | "元" => "CNY",
        "₩" | "원" => "KRW",
        "₹" | "rs" => "INR",
        "₽" | "руб" => "RUB",
        "₺" | "tl" => "TRY",
        "₪" | "nis" => "ILS",
        "₫" => "VND",
        "₱" => "PHP",
        "฿" => "THB",
        "₴" => "UAH",
        "₦" => "NGN",
        "₸" => "KZT",
        "₾" => "GEL",
        "₡" => "CRC",
        "zł" | "zl" => "PLN",
        "kč" => "CZK",
        "ft" => "HUF",
        "fr" | "sfr" => "CHF",
        "r" => "ZAR",
        "rm" => "MYR",
        "rp" => "IDR",
        "lei" => "RON",
        _ => return None,
    };
    Some(code.to_string())
}

/// The anchor when it is one of `candidates`, else the first of them in the
/// list, else the first candidate.
fn pick(candidates: &[&str], list: &[String]) -> String {
    list.iter()
        .find(|code| candidates.contains(&code.as_str()))
        .cloned()
        .unwrap_or_else(|| candidates[0].to_string())
}

fn pick_dollar(list: &[String]) -> String {
    let is_dollar = |code: &String| DOLLARS.contains(&code.as_str());
    if let Some(anchor) = list.first().filter(|code| is_dollar(code)) {
        return anchor.clone();
    }
    let others: Vec<&String> = list
        .iter()
        .filter(|code| is_dollar(code) && *code != "USD")
        .collect();
    let has_usd = list.iter().any(|code| code == "USD");
    match others.as_slice() {
        [only] if !has_usd => (*only).clone(),
        _ => "USD".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    fn list(codes: &[&str]) -> Vec<String> {
        codes.iter().map(ToString::to_string).collect()
    }

    /// Parses against a USD-anchored default list.
    fn p(text: &str) -> Option<(Option<String>, Decimal)> {
        parse_with(text, &["USD", "EUR", "GBP", "JPY", "CNY"])
    }

    fn parse_with(text: &str, codes: &[&str]) -> Option<(Option<String>, Decimal)> {
        parse_in(text, codes, NumberStyle::COMMA_DOT)
    }

    fn parse_in(
        text: &str,
        codes: &[&str],
        style: NumberStyle,
    ) -> Option<(Option<String>, Decimal)> {
        parse_price(text, &list(codes), style).map(|price| (price.code, price.amount))
    }

    fn priced(code: &str, amount: &str) -> Option<(Option<String>, Decimal)> {
        Some((Some(code.to_string()), d(amount)))
    }

    #[test]
    fn codes_in_any_case_and_position() {
        assert_eq!(p("5mxn"), priced("MXN", "5"));
        assert_eq!(p("5 m"), None);
        assert_eq!(p("$12 USD"), priced("USD", "12"));
        assert_eq!(p("€12 USD"), None);
    }

    #[test]
    fn decimal_conventions() {
        // Two kinds of separator: the last is the decimal point.
        assert_eq!(p("1,234.56"), Some((None, d("1234.56"))));
        assert_eq!(p("1.234,56"), Some((None, d("1234.56"))));
        assert_eq!(p("1.234.567,8"), Some((None, d("1234567.8"))));
        assert_eq!(p("1,234,567.89"), Some((None, d("1234567.89"))));
        assert_eq!(p("1 234,56 €"), priced("EUR", "1234.56"));
        assert_eq!(p("1\u{a0}234,56 €"), priced("EUR", "1234.56"));
        assert_eq!(p("CHF 1'234.50"), priced("CHF", "1234.5"));
        assert_eq!(p(".99"), Some((None, d("0.99"))));
        assert_eq!(p("€ .50"), priced("EUR", "0.5"));
        assert_eq!(p("Fr.12"), priced("CHF", "12"));
        assert_eq!(p("12,500 JPY"), priced("JPY", "12500"));
        assert_eq!(p("0.125"), Some((None, d("0.125"))));
        assert_eq!(p("45,9"), Some((None, d("45.9"))));
        assert_eq!(p("1234.567"), Some((None, d("1234.567"))));
        // Repeated: grouping only.
        assert_eq!(p("1,000,000"), Some((None, d("1000000"))));
        assert_eq!(p("1.000.000"), Some((None, d("1000000"))));
        // Indian grouping.
        assert_eq!(p("₹1,00,000"), priced("INR", "100000"));
    }

    #[test]
    fn malformed_numbers() {
        assert_eq!(p("1,2,3"), None);
        assert_eq!(p("1.234.56"), None);
        assert_eq!(p("1,23.456,7"), None);
        assert_eq!(p("12 34"), None);
        assert_eq!(p("1.234,567.8"), None);
    }

    #[test]
    fn trailing_separators_belong_to_the_text() {
        // "45." — the dot has no digit after it, so it is the suffix.
        assert_eq!(p("45."), None);
        assert_eq!(p("kr. 45"), priced("SEK", "45"));
        assert_eq!(p("Fr. 12.50"), priced("CHF", "12.5"));
        assert_eq!(p("45 kr."), priced("SEK", "45"));
    }

    #[test]
    fn not_prices() {
        assert_eq!(p(""), None);
        assert_eq!(p("call 555 1234"), None);
        assert_eq!(p("45 apples"), None);
        assert_eq!(p("EUR"), None);
        assert_eq!(p("-5 EUR"), None);
        assert_eq!(p("5\n6"), None);
        assert_eq!(p("12 to 15 EUR"), None);
        assert_eq!(p(&"9".repeat(60)), None);
    }

    #[test]
    fn full_width_forms() {
        assert_eq!(p("￥１，２００"), priced("JPY", "1200"));
        assert_eq!(p("＄５"), priced("USD", "5"));
        assert_eq!(p("４５．５元。"), priced("CNY", "45.5"));
    }

    #[test]
    fn dollar_resolution() {
        // USD unless the anchor is a dollar, or the list holds exactly one
        // other dollar and no USD.
        assert_eq!(parse_with("$5", &["EUR", "GBP"]), priced("USD", "5"));
        assert_eq!(parse_with("$5", &["EUR", "CAD"]), priced("CAD", "5"));
        assert_eq!(parse_with("$5", &["EUR", "CAD", "AUD"]), priced("USD", "5"));
        assert_eq!(parse_with("$5", &["EUR", "USD", "CAD"]), priced("USD", "5"));
        assert_eq!(parse_with("$5", &["HKD", "USD"]), priced("HKD", "5"));
        assert_eq!(parse_with("$5", &["USD", "HKD"]), priced("USD", "5"));
        // Prefixed dollars are never ambiguous.
        assert_eq!(parse_with("US$5", &["HKD"]), priced("USD", "5"));
    }

    #[test]
    fn yen_resolution() {
        assert_eq!(parse_with("¥5", &["USD", "EUR"]), priced("JPY", "5"));
        assert_eq!(parse_with("¥5", &["USD", "CNY"]), priced("CNY", "5"));
        assert_eq!(parse_with("¥5", &["USD", "JPY", "CNY"]), priced("JPY", "5"));
        assert_eq!(parse_with("¥5", &["USD", "CNY", "JPY"]), priced("CNY", "5"));
        // The anchor wins.
        assert_eq!(parse_with("¥5", &["JPY", "CNY"]), priced("JPY", "5"));
        assert_eq!(parse_with("¥5", &["CNY", "JPY"]), priced("CNY", "5"));
    }

    #[test]
    fn codes_outside_iso_only_when_listed() {
        assert_eq!(p("5 XYZ"), None);
        assert_eq!(parse_with("5 xyz", &["USD", "XYZ"]), priced("XYZ", "5"));
    }
    /// `1.200`: thousands in a price, the user's style for a bare number or
    /// a currency with three decimals.
    #[test]
    fn three_digits_after_one_separator() {
        let (us, de) = (NumberStyle::COMMA_DOT, NumberStyle::DOT_COMMA);
        for style in [us, de] {
            for text in ["1.200 €", "€1,200"] {
                assert_eq!(parse_in(text, &["USD"], style), priced("EUR", "1200"));
            }
        }
        for (text, in_us, in_de) in [
            ("1.200", "1.2", "1200"),
            ("1,200", "1200", "1.2"),
            ("KWD 1.200", "1.2", "1200"),
            ("KWD 1,200", "1200", "1.2"),
            // Thousands of thousands would be odd: `k` scales the number.
            ("£1.250k", "1250", "1250000"),
        ] {
            assert_eq!(parse_in(text, &["USD"], us).unwrap().1, d(in_us), "{text}");
            assert_eq!(parse_in(text, &["USD"], de).unwrap().1, d(in_de), "{text}");
        }
    }

    /// Typed prices read their number like the amount field does.
    #[test]
    fn typed_prices_match_the_amount_field() {
        for style in [
            NumberStyle::COMMA_DOT,
            NumberStyle::DOT_COMMA,
            NumberStyle::SPACE_COMMA,
        ] {
            for number in [
                "1.200", "1,200", "45,99", "45.99", "1,234.5", "1.234,5", "1 234", ".5",
            ] {
                let price = parse_typed(&format!("{number} eur"), &list(&["USD"]), style);
                assert_eq!(
                    price.map(|p| p.amount),
                    crate::expr::eval_in(number, style).ok(),
                    "{number} {style:?}"
                );
            }
        }
    }
}
