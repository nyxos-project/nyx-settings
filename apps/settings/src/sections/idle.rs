/// A time without input, as the pages show it.
pub fn minutes_label(secs: i64) -> String {
    match secs {
        ..=0 => "Never".into(),
        s if s % 60 == 0 => format!("{} min", s / 60),
        s if s < 60 => format!("{s} s"),
        s => format!("{} min {} s", s / 60, s % 60),
    }
}
