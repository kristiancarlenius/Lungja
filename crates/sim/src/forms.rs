//! Druidry: turning into an animal. In a form you are drawn as that animal for everyone, see from behind it, move
//! the way it does, and fight with its claws or teeth (both mouse buttons) instead of your weapons. Health keeps
//! its share of the maximum as you change. Cast the spell to change, press R (or pick a weapon set) to change back.

pub use net::Form;

/// How a form changes you.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// Multiplies maximum health.
    pub health: f32,
    /// Armor added on top of what you wear.
    pub armor: f32,
    /// Walking and running speed, m/s; jumping speed upward.
    pub walk: f32,
    pub run: f32,
    pub jump: f32,
    /// Body height (what fits under a beam), and how far behind it the camera follows.
    pub height: f64,
    pub follow: f32,
    /// Kilograms.
    pub weight: f32,
    /// The item both hands fight with (`data/items.ron`), if any.
    pub weapon: Option<&'static str>,
    /// Multiplies how noticeable you are to creatures.
    pub hide: f32,
    /// Mana a second it costs to stay in the form.
    pub upkeep: f32,
}

pub fn shape(form: Form) -> Shape {
    match form {
        Form::Bear => Shape { health: 1.8, armor: 60.0, walk: 3.2, run: 7.6, jump: 4.0, height: 1.5, follow: 4.6, weight: 420.0, weapon: Some("bear_claws"), hide: 1.2, upkeep: 0.0 },
        Form::Wolf => Shape { health: 1.1, armor: 15.0, walk: 4.6, run: 11.5, jump: 6.6, height: 1.0, follow: 3.4, weight: 55.0, weapon: Some("wolf_fangs"), hide: 0.7, upkeep: 0.0 },
        Form::Bird => Shape { health: 0.5, armor: 0.0, walk: 1.6, run: 2.4, jump: 3.0, height: 0.6, follow: 4.2, weight: crate::flight::MASS, weapon: None, hide: 0.8, upkeep: 0.0 },
    }
}
