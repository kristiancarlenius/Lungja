use super::data::NameStyle;
use crate::rng::Rng;

fn join(a: &str, b: &str) -> String {
    // Drop a doubled letter where syllables meet ("Mar" + "ric" gives "Maric").
    let mut s = a.to_string();
    let first = b.chars().next();
    let doubled = a.chars().last().zip(first).is_some_and(|(x, y)| x.to_ascii_lowercase() == y && a.len() > 1 && b.len() > 2);
    let b = if doubled { &b[first.map_or(0, char::len_utf8)..] } else { b };
    s.push_str(b);
    s
}

pub fn given(style: &NameStyle, female: bool, rng: &mut Rng) -> String {
    let start = rng.pick(&style.given_start);
    let end = if female { rng.pick(&style.female_end) } else { rng.pick(&style.male_end) };
    join(start, end)
}

pub fn family(style: &NameStyle, rng: &mut Rng) -> String {
    if style.family_start.is_empty() || style.family_end.is_empty() {
        return String::new();
    }
    join(rng.pick(&style.family_start), rng.pick(&style.family_end))
}

pub fn full(style: &NameStyle, given: &str, family: &str) -> String {
    if family.is_empty() {
        return given.to_string();
    }
    style.family_format.replace("{given}", given).replace("{family}", family)
}

pub fn place(style: &NameStyle, rng: &mut Rng) -> String {
    let n = join(rng.pick(&style.place_start), rng.pick(&style.place_end));
    let mut c = n.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => n,
    }
}

/// Fills `{key}` placeholders in a pattern.
pub fn fill(pattern: &str, pairs: &[(&str, &str)]) -> String {
    let mut s = pattern.to_string();
    for (k, v) in pairs {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

/// A name not in `taken` yet: rerolls a few times, then adds a roman numeral.
pub fn unique(taken: &mut std::collections::BTreeSet<String>, mut make: impl FnMut() -> String) -> String {
    for _ in 0..20 {
        let n = make();
        if taken.insert(n.clone()) {
            return n;
        }
    }
    let base = make();
    for k in 2.. {
        let n = format!("{base} {}", roman(k));
        if taken.insert(n.clone()) {
            return n;
        }
    }
    unreachable!()
}

fn roman(mut n: u32) -> String {
    const T: [(u32, &str); 9] = [(100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];
    let mut s = String::new();
    for (v, r) in T {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}
