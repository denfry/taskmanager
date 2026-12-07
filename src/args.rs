//! Command line. rustyfiles starts the add-on with `--lang <code>` (gelenmedya/rustyfiles#1156); both
//! `--lang ru-RU` and `--lang=ru-RU` are read. Anything else is ignored, so a newer rustyfiles that passes more does not
//! stop an older add-on from starting.

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub lang: Option<String>,
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Args {
    let mut out = Args::default();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) => (n.to_string(), Some(v.to_string())),
            None => (a, None),
        };
        let slot = match name.as_str() {
            "--lang" => &mut out.lang,
            _ => continue,
        };
        *slot = inline.or_else(|| it.next()).filter(|v| !v.is_empty() && !v.starts_with("--"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(a: &[&str]) -> Args {
        parse(a.iter().map(|s| s.to_string()))
    }

    #[test]
    fn both_forms_are_read() {
        assert_eq!(p(&["--lang", "ru-RU"]).lang.as_deref(), Some("ru-RU"));
        assert_eq!(p(&["--lang=de-DE"]).lang.as_deref(), Some("de-DE"));
    }

    #[test]
    fn unknown_and_missing_values_are_ignored() {
        assert_eq!(p(&["--future", "x", "--lang"]), Args::default());
        assert_eq!(p(&["--lang", "--other"]).lang, None);
    }
}
