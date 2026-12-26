//! Text formatting shared by every view.

use chrono::{DateTime, Local};
use std::time::Duration;

/// Size with binary units and up to two decimals, trailing zeros trimmed, with the decimal
/// comma of the interface's language.
pub fn size(n: u64) -> String {
    let mut value = n as f64;
    let mut unit = "B";
    for next in ["KiB", "MiB", "GiB", "TiB"] {
        // From here up two decimals would round to "1024", which is 1 of the next unit.
        if value < 1023.995 {
            break;
        }
        value /= 1024.0;
        unit = next;
    }
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.').replace('.', ",");
    format!("{text} {unit}")
}

/// Thousands with a dot, as es-ES `N0`.
pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

/// `m:ss`.
pub fn elapsed(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

const MONTHS: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"];

/// `n` with the right noun: `1 error`, `2 errores`.
pub fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{} {}", count(n), if n == 1 { one } else { many })
}

/// `Hoy, HH:mm`, `Ayer, HH:mm` or `d MMM, HH:mm`, with the year when it is another one.
pub fn when(at: DateTime<Local>, now: DateTime<Local>) -> String {
    let days = (now.date_naive() - at.date_naive()).num_days();
    let time = at.format("%H:%M");
    let year = if at.format("%Y").to_string() == now.format("%Y").to_string() { String::new() } else { at.format(" %Y").to_string() };
    match days {
        0 => format!("Hoy, {time}"),
        1 => format!("Ayer, {time}"),
        _ => format!("{} {}{year}, {time}", at.format("%-d"), MONTHS[at.format("%m").to_string().parse::<usize>().unwrap_or(1) - 1]),
    }
}

/// `d MMM yyyy, HH:mm` in local time, es-ES month names.
pub fn date(t: std::time::SystemTime) -> String {
    let at: DateTime<Local> = t.into();
    let month = MONTHS[at.format("%m").to_string().parse::<usize>().unwrap_or(1) - 1];
    format!("{} {month} {}", at.format("%-d"), at.format("%Y, %H:%M"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_sizes() {
        assert_eq!(count(1234567), "1.234.567");
        assert_eq!(count(12), "12");
        assert_eq!(size(0), "0 B");
        assert_eq!(size(512), "512 B");
        assert_eq!(size(1025), "1 KiB");
        assert_eq!(size(1536), "1,5 KiB");
        assert_eq!(size(1024 * 1024 - 1), "1 MiB", "never \"1024 KiB\"");
        assert_eq!(plural(1, "error", "errores"), "1 error");
        assert_eq!(plural(1200, "error", "errores"), "1.200 errores");
        assert_eq!(size(5 * 1024u64.pow(5)), "5120 TiB");
    }

    #[test]
    fn dates_from_another_year_say_so() {
        use chrono::TimeZone;
        let at = |y, m, d| Local.with_ymd_and_hms(y, m, d, 9, 5, 0).unwrap();
        assert_eq!(when(at(2026, 1, 2), at(2026, 1, 2)), "Hoy, 09:05");
        assert_eq!(when(at(2025, 12, 31), at(2026, 1, 1)), "Ayer, 09:05");
        assert_eq!(when(at(2026, 3, 4), at(2026, 5, 1)), "4 mar, 09:05");
        assert_eq!(when(at(2025, 3, 4), at(2026, 3, 4)), "4 mar 2025, 09:05");
    }
}
