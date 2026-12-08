use crate::rng::Rng;

const STARTS: &[&str] = &["Ash", "Bram", "Cal", "Dun", "Eld", "Fen", "Glen", "Hal", "Ivers", "Kel", "Lin", "Mar", "Nor", "Oak", "Pel", "Rav", "Stan", "Thorn", "Wil", "Yar"];
const ENDS: &[&str] = &["ford", "wick", "ton", "brook", "stead", "hollow", "mere", "by", "dale", "holm", "bury", "well", "gate", "moor"];

/// Placeholder town names until cultures and languages exist.
pub fn town_name(rng: &mut Rng) -> String {
    let a = STARTS[(rng.next_u64() % STARTS.len() as u64) as usize];
    let b = ENDS[(rng.next_u64() % ENDS.len() as u64) as usize];
    format!("{a}{b}")
}
