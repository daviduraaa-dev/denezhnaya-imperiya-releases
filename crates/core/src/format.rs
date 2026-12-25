//! Запись денег и дат для игрока.

/// `-1234567.8` → `-$1 234 568`.
pub fn money(amount: f64) -> String {
    let mut out = String::from(if amount < 0.0 { "-$" } else { "$" });
    let digits = (amount.abs() + 0.5).floor().to_string();
    for (i, digit) in digits.chars().enumerate() {
        if amount.is_finite() && i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(digit);
    }
    out
}

/// Игровая дата: в месяце 30 дней, в году 360, день 0 — 01.01.1990.
pub fn date(day: u32) -> String {
    let year = 1990 + day / 360;
    let month = day % 360 / 30 + 1;
    format!("{:02}.{month:02}.{year}", day % 30 + 1)
}
