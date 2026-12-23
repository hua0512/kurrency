//! Reading a written number (DESIGN §2): one set of rules for typing, smart
//! paste and the palette, so the same text is the same amount everywhere.
//!
//! - With two kinds of separator the last one is the decimal point
//!   (`1,234.56`, `1.234,56`, `1'234.50`), whatever the number style.
//! - One separator repeated groups thousands (`1,000,000`, `1.000.000`).
//! - A single `.` or `,` is the decimal point (`45,99`, `45.99`), unless it
//!   is shaped like thousands (`1,200`): then the number style decides, or
//!   for a pasted price its currency does (see [`Lone`]).
//! - Spaces, `'` and `_` only ever group.
//!
//! Plain Rust without GPUI.

use rust_decimal::Decimal;

use crate::money::NumberStyle;

/// What a lone separator before exactly three digits (`1,200`, `1.200`) is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lone {
    /// Whatever the number style uses it for: thousands when it is the
    /// style's grouping separator, else the decimal point.
    ByStyle,
    /// Thousands, in any style.
    Thousands,
}

/// How strictly to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reading {
    /// Text being typed: the last group may still be short (`1,234,5` on the
    /// way to `1,234,567`), and an edited group may have any length.
    Typed,
    /// Finished text: groups must be whole.
    Whole,
}

/// A number read from text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Number {
    pub value: Decimal,
    /// Whether `.` or `,` stood for something else than in the number style
    /// (`45,99` in `1,234.56`), so the reading is worth showing.
    pub foreign: bool,
}

/// `text` with full-width forms (`１２．５`, `（`, `＋`), as Chinese and
/// Japanese input methods type them, made plain.
pub(crate) fn half_width(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{ff01}'..='\u{ff5e}' => char::from((c as u32 - 0xfee0) as u8),
            '\u{3000}' => ' ',
            '。' => '.',
            '￥' => '¥',
            '￡' => '£',
            c => c,
        })
        .collect()
}

/// A separator that only ever groups.
pub(crate) fn is_grouping_only(c: char) -> bool {
    is_space(c) || matches!(c, '\'' | '’' | '_')
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\u{a0}' | '\u{2007}' | '\u{2009}' | '\u{202f}')
}

/// Reads `text`, which holds only digits, `.`, `,` and grouping separators
/// ([`is_grouping_only`]). `None` when the separators make no number.
pub(crate) fn read(text: &str, style: NumberStyle, lone: Lone, reading: Reading) -> Option<Number> {
    let count = |c: char| text.matches(c).count();
    let (dots, commas) = (count('.'), count(','));
    let grouped = text.contains(is_grouping_only);
    let point = match (dots, commas) {
        (0, 0) => None,
        // One of them, once.
        (1, 0) | (0, 1) => {
            let at = text.find(['.', ','])?;
            let (before, after) = (&text[..at], &text[at + 1..]);
            let thousands = !grouped
                && (1..=3).contains(&before.len())
                && !before.starts_with('0')
                && after.len() == 3
                && (lone == Lone::Thousands || text[at..].starts_with(style.group));
            (!thousands).then_some(at)
        }
        // One of them, repeated: it groups.
        (_, 0) | (0, _) => None,
        // Both: the last is the decimal point, which appears once.
        _ => {
            let at = text.rfind(['.', ','])?;
            if text[at..].starts_with('.') && dots > 1 || text[at..].starts_with(',') && commas > 1
            {
                return None;
            }
            Some(at)
        }
    };
    let (int_part, frac) = match point {
        Some(at) => (&text[..at], &text[at + 1..]),
        None => (text, ""),
    };
    if !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    // One kind of grouping separator (any space counts as the same).
    let mut kinds = int_part
        .chars()
        .filter(|c| !c.is_ascii_digit())
        .map(|c| if is_space(c) { ' ' } else { c });
    let kind = kinds.next();
    if kinds.any(|c| Some(c) != kind) {
        return None;
    }
    let decimal = point.and_then(|at| text[at..].chars().next());
    let foreign_group = kind.filter(|c| matches!(c, '.' | ',') && *c != style.group);
    let foreign_point = decimal.filter(|c| *c != style.decimal && !frac.is_empty());

    if let Some(kind) = kind {
        let groups: Vec<&str> = int_part.split(|c: char| !c.is_ascii_digit()).collect();
        // Separators that can only group need no shape while typing.
        let certain = foreign_group.is_none()
            && (!matches!(kind, '.' | ',') || (point.is_some() && foreign_point.is_none()));
        if !(reading == Reading::Typed && certain) && !whole_groups(&groups, point, reading) {
            return None;
        }
    }

    let mut literal: String = int_part.chars().filter(char::is_ascii_digit).collect();
    if literal.is_empty() && frac.is_empty() {
        return None;
    }
    if literal.is_empty() {
        literal.push('0');
    }
    if !frac.is_empty() {
        literal.push('.');
        literal.push_str(frac);
    }
    Some(Number {
        value: literal.parse().ok()?,
        foreign: foreign_group.is_some() || foreign_point.is_some(),
    })
}

/// Whether `groups` are thousands: one to three digits, then groups of
/// three. Indian grouping (`1,00,000`) has groups of two before the last.
/// While typing, the last group may be short when no decimal point follows.
fn whole_groups(groups: &[&str], point: Option<usize>, reading: Reading) -> bool {
    let [first, middle @ .., last] = groups else {
        return true;
    };
    let last_ok = if reading == Reading::Typed && point.is_none() {
        last.len() <= 3
    } else {
        last.len() == 3
    };
    last_ok && (1..=3).contains(&first.len()) && middle.iter().all(|g| (2..=3).contains(&g.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const US: NumberStyle = NumberStyle::COMMA_DOT;
    const DE: NumberStyle = NumberStyle::DOT_COMMA;
    const FR: NumberStyle = NumberStyle::SPACE_COMMA;

    fn typed(text: &str, style: NumberStyle) -> Option<String> {
        read(text, style, Lone::ByStyle, Reading::Typed).map(|n| n.value.normalize().to_string())
    }

    fn whole(text: &str, style: NumberStyle) -> Option<String> {
        read(text, style, Lone::ByStyle, Reading::Whole).map(|n| n.value.normalize().to_string())
    }

    fn is(value: &str) -> Option<String> {
        Some(value.to_string())
    }

    /// Text that can only be read one way is the same in every number style.
    #[test]
    fn unambiguous_numbers_ignore_the_style() {
        for style in [US, DE, FR] {
            for (text, value) in [
                ("45,99", "45.99"),
                ("45.99", "45.99"),
                ("0.125", "0.125"),
                ("0,125", "0.125"),
                ("1234.567", "1234.567"),
                ("1234,567", "1234.567"),
                ("1,234.56", "1234.56"),
                ("1.234,56", "1234.56"),
                ("1 234,56", "1234.56"),
                ("1\u{202f}234.567", "1234.567"),
                ("1'234.50", "1234.5"),
                ("1,000,000", "1000000"),
                ("1.000.000", "1000000"),
                ("1,00,000", "100000"),
                (".5", "0.5"),
                (",5", "0.5"),
                ("5.", "5"),
                ("5,", "5"),
            ] {
                assert_eq!(typed(text, style), is(value), "typed {text} {style:?}");
                assert_eq!(whole(text, style), is(value), "whole {text} {style:?}");
            }
            for text in ["", ".", ",", "1.2.3", "1,2,3", "1,23.456,7", "1.234,567.8"] {
                assert_eq!(typed(text, style), None, "typed {text} {style:?}");
                assert_eq!(whole(text, style), None, "whole {text} {style:?}");
            }
        }
    }

    /// `1,200` and `1.200` are the only ambiguous shape.
    #[test]
    fn a_lone_separator_before_three_digits_follows_the_style() {
        for (style, comma, dot) in [(US, "1200", "1.2"), (DE, "1.2", "1200"), (FR, "1.2", "1.2")] {
            assert_eq!(typed("1,200", style), is(comma), "{style:?}");
            assert_eq!(typed("1.200", style), is(dot), "{style:?}");
            for text in ["1,200", "1.200"] {
                let price = read(text, style, Lone::Thousands, Reading::Whole).unwrap();
                assert_eq!(price.value, Decimal::from(1200), "{text} {style:?}");
            }
        }
    }

    #[test]
    fn typing_accepts_unfinished_groups() {
        for (text, value) in [("1,234,", "1234"), ("1,234,5", "12345")] {
            assert_eq!(typed(text, US), is(value), "{text}");
            assert_eq!(whole(text, US), None, "{text}");
        }
        assert_eq!(typed("1.234.5", DE), is("12345"));
        // A digit deleted from a grouped amount keeps it readable, but only
        // in the user's own style.
        assert_eq!(typed("1,34.50", US), is("134.5"));
        assert_eq!(typed("1,34.50", DE), None);
        assert_eq!(whole("1,34.50", US), None);
        assert_eq!(typed("1_00", US), is("100"));
        assert_eq!(whole("12 34", US), None);
    }

    #[test]
    fn full_width_forms() {
        assert_eq!(half_width("（１２。５＋３）＊２"), "(12.5+3)*2");
        assert_eq!(half_width("￥１，２００　ｊｐｙ"), "¥1,200 jpy");
        assert_eq!(half_width("45,99 €"), "45,99 €");
    }

    /// Only a `.` or `,` in an unusual role is worth pointing out.
    #[test]
    fn foreign_separators() {
        let foreign = |text: &str, style| {
            read(text, style, Lone::ByStyle, Reading::Typed)
                .unwrap()
                .foreign
        };
        for text in ["45.99", "1,234.56", "1,200", "1 234", "5,", "12"] {
            assert!(!foreign(text, US), "{text}");
        }
        for text in ["45,99", "1.234,56", "1.000.000"] {
            assert!(foreign(text, US), "{text}");
        }
        assert!(!foreign("45,99", DE));
        assert!(foreign("45.99", DE));
        assert!(foreign("1.234,56", FR));
    }
}
