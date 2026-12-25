//! Display units. Temperatures are stored and sent to hardware in Celsius;
//! only what the user sees and types follows their °C / °F preference.

use crate::prefs::{self, TempUnit};

pub fn fahrenheit() -> bool {
    prefs::get().temp_unit == TempUnit::Fahrenheit
}

pub fn symbol() -> &'static str {
    if fahrenheit() { "°F" } else { "°C" }
}

/// Celsius to the unit being shown.
pub fn from_celsius(c: f64) -> f64 {
    if fahrenheit() { celsius_to_fahrenheit(c) } else { c }
}

/// A value in the unit being shown, back to whole-degree Celsius.
pub fn to_celsius(v: f64) -> i64 {
    if fahrenheit() { fahrenheit_to_celsius(v) } else { v.round() as i64 }
}

/// Spin-button and slider step: 2 °F is about 1 °C, so steps don't repeat a Celsius value.
pub fn step() -> f64 {
    if fahrenheit() { 2.0 } else { 1.0 }
}

pub fn celsius_to_fahrenheit(c: f64) -> f64 {
    c * 9.0 / 5.0 + 32.0
}

pub fn fahrenheit_to_celsius(f: f64) -> i64 {
    ((f - 32.0) * 5.0 / 9.0).round() as i64
}

/// Hours and minutes for `DateTime::format`, on the bar's 12- or 24-hour clock.
pub fn clock_format() -> &'static str {
    clock_pattern(crate::sections::barlayout::clock_twelve(), false)
}

/// [`clock_format`] with the seconds.
pub fn clock_seconds_format() -> &'static str {
    clock_pattern(crate::sections::barlayout::clock_twelve(), true)
}

fn clock_pattern(twelve: bool, seconds: bool) -> &'static str {
    match (twelve, seconds) {
        (true, true) => "%-I:%M:%S %p",
        (true, false) => "%-I:%M %p",
        (false, true) => "%H:%M:%S",
        (false, false) => "%H:%M",
    }
}

/// `at` as `around` writes it, with the clock in place of its `{}` ("%a {}": "Fri 2:20 PM").
pub fn clock(at: &gtk::glib::DateTime, around: &str) -> String {
    at.format(&around.replace("{}", clock_format())).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// The time now, written as [`clock`] does.
pub fn clock_now(around: &str) -> String {
    gtk::glib::DateTime::now_local().map(|d| clock(&d, around)).unwrap_or_default()
}

/// "just now", "5 min ago", "2 h ago", "3 days ago".
pub fn ago(secs: i64) -> String {
    match secs.max(0) {
        0..=59 => "just now".into(),
        s @ 60..=3599 => format!("{} min ago", s / 60),
        s @ 3600..=86_399 => format!("{} h ago", s / 3600),
        s @ 86_400..=172_799 => format!("{} day ago", s / 86_400),
        s => format!("{} days ago", s / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ago_text() {
        assert_eq!(ago(5), "just now");
        assert_eq!(ago(150), "2 min ago");
        assert_eq!(ago(7200), "2 h ago");
        assert_eq!(ago(86_400), "1 day ago");
        assert_eq!(ago(3 * 86_400), "3 days ago");
    }

    #[test]
    fn the_clock_has_the_hours_you_chose() {
        let at = gtk::glib::DateTime::from_local(2026, 12, 24, 20, 5, 9.0).unwrap();
        let text = |twelve, seconds| at.format(clock_pattern(twelve, seconds)).unwrap().to_string();
        assert_eq!(text(true, false), "8:05 PM");
        assert_eq!(text(false, false), "20:05");
        assert_eq!(text(true, true), "8:05:09 PM");
        assert_eq!(text(false, true), "20:05:09");
    }

    #[test]
    fn converts() {
        assert_eq!(celsius_to_fahrenheit(0.0), 32.0);
        assert_eq!(celsius_to_fahrenheit(100.0), 212.0);
        assert_eq!(celsius_to_fahrenheit(57.0), 134.6);
        assert_eq!(fahrenheit_to_celsius(212.0), 100);
        assert_eq!(fahrenheit_to_celsius(134.6), 57);
    }

    #[test]
    fn whole_celsius_survives_a_round_trip_through_displayed_fahrenheit() {
        // What the fan curve editor shows (rounded to a whole °F) converts back to the same °C.
        for c in 0..=110 {
            let shown = celsius_to_fahrenheit(c as f64).round();
            assert_eq!(fahrenheit_to_celsius(shown), c, "{c}°C shown as {shown}°F");
        }
    }
}
