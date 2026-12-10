//! Number formatting shared by filter evidence, ranking explanations and the report.

/// "1234567" -> "1,234,567".
fn group_thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    grouped
}

/// Whole euros with thousands separators: "€11,858".
pub fn eur(amount: f64) -> String {
    format!("€{}", group_thousands(amount.round().max(0.0) as u64))
}

/// Euros that keeps cents only when there are any: "€9,800" or "€72.50".
pub fn eur_exact(amount: f64) -> String {
    let cents = (amount * 100.0).round().max(0.0) as u64;
    if cents.is_multiple_of(100) {
        format!("€{}", group_thousands(cents / 100))
    } else {
        format!("€{}.{:02}", group_thousands(cents / 100), cents % 100)
    }
}

/// Makes untrusted text safe to print on a terminal: control characters
/// (including escape sequences' ESC byte), line breaks and invisible
/// direction/zero-width characters are replaced, so a venue name cannot move
/// the cursor, clear the screen or hide text. Readable text is kept. This only
/// changes what is displayed, never the stored source record.
pub fn sanitize(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\n' | '\r' | '\t' => ' ',
            '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}'
            | '\u{feff}' => '\u{fffd}',
            c if c.is_control() => '\u{fffd}',
            c => c,
        })
        .collect()
}

/// Whole euros, except that an amount within one euro of `reference` (but not
/// equal to it) shows cents. This keeps a cost just over a budget from reading
/// as equal to it ("€15,000.40" against "€15,000", never "€15,000" against "€15,000").
pub fn eur_near(amount: f64, reference: f64) -> String {
    let gap = (amount - reference).abs();
    if (0.005..1.0).contains(&gap) {
        let cents = (amount * 100.0).round().max(0.0) as u64;
        format!("€{}.{:02}", group_thousands(cents / 100), cents % 100)
    } else {
        eur(amount)
    }
}
