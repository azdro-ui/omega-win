//! Local dates and times, in minutes since 1970-01-01 00:00: what the notes' reminders are written with and what the
//! clock's calendar is drawn from.

const DAY: i64 = 1440;
pub const MONTHS: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
pub const WEEK: [&str; 7] = ["domingo", "segunda", "terça", "quarta", "quinta", "sexta", "sábado"];

pub fn now() -> i64 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    at(days(t.wYear as i64, t.wMonth as i64, t.wDay as i64), t.wHour as i64, t.wMinute as i64)
}
/// days since 1970-01-01 (Howard Hinnant's civil calendar)
pub fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
/// (year, month, day)
pub fn civil(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}
pub fn at(day: i64, h: i64, m: i64) -> i64 { day * DAY + h * 60 + m }
pub fn day_of(t: i64) -> i64 { t.div_euclid(DAY) }
/// 0 = Sunday
pub fn weekday(day: i64) -> usize { (day + 4).rem_euclid(7) as usize }
/// that day, when there is one (not 31/02)
fn date(y: i64, m: i64, d: i64) -> Option<i64> { let k = days(y, m, d); (civil(k) == (y, m, d)).then_some(k) }

/// "15:30", "15h30", "9h"
fn hour(w: &str) -> Option<i64> {
    let (h, m) = w.split_once([':', 'h'])?;
    let ok = |s: &str| (1..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    if !ok(h) || !(ok(m) && m.len() == 2 || m.is_empty() && w.ends_with('h')) { return None; }
    let (h, m) = (h.parse::<i64>().ok()?, if m.is_empty() { 0 } else { m.parse().ok()? });
    (h < 24 && m < 60).then_some(h * 60 + m)
}
/// "10min", "+45", "+2h", "+1h30": minutes from now. A bare "2h" is the hour, two o'clock
fn after(w: &str) -> Option<i64> {
    let n = |s: &str| s.parse::<i64>().ok().filter(|n| (1..=10_000).contains(n));
    if let Some(r) = w.strip_suffix("min") { return n(r.trim_start_matches('+')); }
    let w = w.strip_prefix('+')?;
    match w.split_once('h') { Some((h, m)) => Some(n(h)? * 60 + if m.is_empty() { 0 } else { n(m)? }), None => n(w) }
}
/// "hoje", "amanhã", "seg", "terça-feira", "25/12", "25/12/2027"; and whether it is a weekday
fn day(w: &str, today: i64) -> Option<(i64, bool)> {
    let w = w.trim_end_matches("-feira").replace('ã', "a").replace('ç', "c").replace('á', "a");
    match w.as_str() { "hoje" => return Some((today, false)), "amanha" => return Some((today + 1, false)), _ => {} }
    let names = ["domingo", "segunda", "terca", "quarta", "quinta", "sexta", "sabado"];
    if let Some(k) = names.iter().position(|n| *n == w || n[..3] == w) { return Some((today + (k as i64 - weekday(today) as i64).rem_euclid(7), true)); }
    let p: Vec<i64> = w.split('/').map(|n| n.parse().ok().filter(|_| n.len() <= 4 && n.bytes().all(|b| b.is_ascii_digit()))).collect::<Option<_>>()?;
    let y = civil(today).0;
    match p[..] {
        [d, m] => date(y, m, d).filter(|&k| k >= today).or_else(|| date(y + 1, m, d)).map(|k| (k, false)),
        [d, m, y] => date(if y < 100 { 2000 + y } else { y }, m, d).map(|k| (k, false)),
        _ => None,
    }
}
/// What was typed after an "@": when, and how many of the words said it. None: not a time, or (not `done`) the hour may
/// still be coming. A day alone is 9 in the morning.
pub fn parse(words: &[&str], now: i64, done: bool) -> Option<(i64, usize)> {
    let low: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let (first, today) = (low.first()?, day_of(now));
    if let Some(m) = after(first) { return Some((now + m, 1)); }
    if let Some(h) = hour(first) { let t = today * DAY + h; return Some((if t > now { t } else { t + DAY }, 1)); }
    let (d, week) = day(first, today)?;
    let skip = 1 + low.get(1).is_some_and(|w| ["às", "as", "à"].contains(&w.as_str())) as usize;
    let (h, used) = match low.get(skip) { Some(w) => hour(w).map_or((540, 1), |h| (h, skip + 1)), None if done => (540, skip), None => return None };
    let t = d * DAY + h;
    if t > now { Some((t, used)) } else if week { Some((t + 7 * DAY, used)) } else { None }
}

/// "23/12 14:32"; the year too when it could be taken for another
pub fn stamp(t: i64, now: i64) -> String {
    let (y, m, d) = civil(day_of(t));
    let year = if (t - now).abs() > 170 * DAY { format!("/{y}") } else { String::new() };
    format!("{d:02}/{m:02}{year} {}", clock(t))
}
pub fn clock(t: i64) -> String { let m = t.rem_euclid(DAY); format!("{:02}:{:02}", m / 60, m % 60) }
/// A stamp read back: without a year, the one that puts it nearest to now.
pub fn read(date_: &str, clock: &str, now: i64) -> Option<i64> {
    let h = hour(clock)?;
    let p: Vec<i64> = date_.split('/').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    let y = civil(day_of(now)).0;
    match p[..] {
        [d, m] => (y - 1..=y + 1).filter_map(|y| date(y, m, d)).map(|k| k * DAY + h).min_by_key(|t| (t - now).abs()),
        [d, m, y] => date(y, m, d).map(|k| k * DAY + h),
        _ => None,
    }
}
/// as said to someone: "hoje 14:32", "amanhã 09:00", "sexta 10:00", "25/12 10:00"
pub fn say(t: i64, now: i64) -> String {
    let (d, today) = (day_of(t), day_of(now));
    let day = match d - today { 0 => "hoje", 1 => "amanhã", 2..=6 => WEEK[weekday(d)], _ => return stamp(t, now) };
    format!("{day} {}", clock(t))
}

#[cfg(test)]
mod tests {
    use super::*;
    // Wednesday, 23/12/2026, 14:32
    fn t() -> i64 { at(days(2026, 12, 23), 14, 32) }
    #[test]
    fn the_calendar_is_right() {
        assert_eq!((days(1970, 1, 1), weekday(0), weekday(days(2026, 12, 23))), (0, 4, 3));
        for d in (-200_000..200_000).step_by(17) { let (y, m, k) = civil(d); assert_eq!(days(y, m, k), d); }
        assert_eq!((date(2027, 2, 29), date(2028, 2, 29).is_some()), (None, true));
    }
    #[test]
    fn times_as_they_are_typed() {
        let p = |s: &str, done| parse(&s.split(' ').collect::<Vec<_>>(), t(), done).map(|(w, n)| (say(w, t()), n));
        let is = |s: &str, w: &str, n| assert_eq!(p(s, false), Some((w.to_owned(), n)), "{s}");
        is("15:30", "hoje 15:30", 1);
        is("9h", "amanhã 09:00", 1); // already past today
        is("15h05", "hoje 15:05", 1);
        is("10min", "hoje 14:42", 1);
        is("+2h", "hoje 16:32", 1);
        is("+1h30", "hoje 16:02", 1);
        is("amanhã 9h", "amanhã 09:00", 2);
        is("Seg às 14h", "segunda 14:00", 3);
        is("quarta 9h", "30/12 09:00", 2); // today's has gone
        is("qua 18h", "hoje 18:00", 2);
        is("25/12 10:00", "sexta 10:00", 2);
        is("sexta comprar", "sexta 09:00", 1);
        is("5/1 8h", "05/01 08:00", 2);
        assert_eq!((p("amanhã", false), p("amanhã às", false)), (None, None), "the hour may still be coming");
        assert_eq!(p("amanhã", true), Some(("amanhã 09:00".into(), 1)));
        for s in ["", "joao", "25:00", "9:5", "31/02 9h", "hoje 9h", "2h30m", "15", "1/2/3/4", "seguro"] { assert_eq!(p(s, true), None, "{s}"); }
    }
    #[test]
    fn stamps_read_back() {
        for w in [t() + 5, t() - 300_000, t() + 90 * DAY, t() + 400 * DAY] {
            let s = stamp(w, t());
            let (d, c) = s.split_once(' ').unwrap();
            assert_eq!(read(d, c, t()), Some(w), "{s}");
        }
        assert_eq!(read("99/99", "10:00", t()), None);
    }
}
