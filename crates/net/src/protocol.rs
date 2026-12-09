use glam::{DVec3, Quat, Vec3};
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 7;

/// What a player chose at character creation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Character {
    /// Race id from data/races.ron.
    pub race: String,
    /// Standing height in meters. Sets the eye height and the body.
    pub height: f32,
}

impl Default for Character {
    fn default() -> Self {
        Character { race: "human".into(), height: 1.75 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ClientMsg {
    Hello { version: u32, name: String, character: Character },
    /// `view_tick` is the server tick the client is currently rendering, used to rewind targets for melee hits.
    PlayerState { pos: DVec3, yaw: f32, pitch: f32, sprint: bool, view_tick: f64 },
    Interact { entity: u64 },
    /// Mouse button for a hand went down or up. Hand 0 is left, 1 is right.
    Hand { hand: u8, down: bool },
    SelectSlot(u8),
    Equip { slot: u8, hand: u8, item: Option<u16> },
    /// Put on an armor piece, or take off whatever is worn in that armor slot.
    Wear { slot: u8, item: Option<u16> },
    Dodge,
    Goodbye,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ServerMsg {
    Welcome { player: u64, tick_rate: u32, world: WorldInfo },
    Rejected { reason: String },
    Snapshot(Snapshot),
    Status(PlayerStatus),
    Teleport(DVec3),
    /// Velocity change for the local player, for knockback.
    Impulse(Vec3),
    Event(GameEvent),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum GameEvent {
    /// You hit something.
    Hit { target: u64, damage: f32, head: bool, kill: bool, blocked: bool, stagger: bool },
    /// You turned an attack aside with a well timed block.
    Parry { attacker: u64 },
    /// Something hit you.
    Hurt { damage: f32, blocked: bool },
    Xp { amount: u32 },
    LevelUp { level: u32 },
    /// A skill went up. `skill` is the index into `sim::items::Skill::ALL`.
    SkillUp { skill: u8, level: u8 },
    Loot { items: Vec<u16> },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayerStatus {
    pub health: f32,
    pub max_health: f32,
    pub stamina: f32,
    pub max_stamina: f32,
    pub mana: f32,
    pub max_mana: f32,
    pub active: u8,
    pub loadouts: [[Option<u16>; 2]; 5],
    pub dead: bool,
    /// Seconds of red flash left after taking damage.
    pub hurt: f32,
    pub level: u32,
    pub xp: u32,
    pub xp_next: u32,
    pub armor: f32,
    pub inventory: Vec<u16>,
    pub worn: [Option<u16>; 5],
    pub health_regen: f32,
    pub stamina_regen: f32,
    pub mana_regen: f32,
    /// Skill levels and progress to the next level, indexed like `sim::items::Skill::ALL`.
    pub skills: [u8; 17],
    pub skill_progress: [f32; 17],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldInfo {
    pub seed: u64,
    pub name: String,
    pub spawn: DVec3,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub tick: u64,
    pub time_of_day: f32,
    pub entities: Vec<EntityState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EntityState {
    pub id: u64,
    pub kind: EntityKind,
    pub pos: DVec3,
    pub rot: Quat,
    /// Kind specific flags. Doors and chests: 1 open. Creatures: see the FLAG constants.
    pub state: u16,
    /// Health as a fraction of 255, or 255 for things without health.
    pub hp: u8,
    pub level: u8,
}

pub const FLAG_DEAD: u16 = 1;
pub const FLAG_HURT: u16 = 2;
/// The strike of an attack is happening.
pub const FLAG_ATTACK: u16 = 4;
pub const FLAG_SLOWED: u16 = 8;
/// Winding up an attack: the tell the player reacts to.
pub const FLAG_WINDUP: u16 = 16;
pub const FLAG_STAGGER: u16 = 32;
/// Holding a shield up.
pub const FLAG_GUARD: u16 = 64;
/// Drawing a bow.
pub const FLAG_DRAW: u16 = 128;
pub const FLAG_MOVING: u16 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EntityKind {
    Player,
    Door,
    Prop(PropKind),
    Creature(CreatureKind),
    Projectile(ProjectileKind),
    Chest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreatureKind {
    Wolf,
    Dummy,
    Skeleton,
    SkeletonGuard,
    SkeletonArcher,
    SkeletonLord,
}

/// Sphere in the creature's local frame, which faces +z.
#[derive(Debug, Clone, Copy)]
pub struct Hitbox {
    pub center: Vec3,
    pub radius: f32,
    pub head: bool,
}

const fn hb(x: f32, y: f32, z: f32, radius: f32, head: bool) -> Hitbox {
    Hitbox { center: Vec3::new(x, y, z), radius, head }
}

const HUMANOID: [Hitbox; 6] = [
    hb(0.0, 1.62, 0.02, 0.15, true),
    hb(0.0, 1.32, 0.0, 0.24, false),
    hb(0.0, 1.02, 0.0, 0.22, false),
    hb(0.0, 0.74, 0.0, 0.2, false),
    hb(0.0, 0.42, 0.0, 0.19, false),
    hb(0.0, 0.14, 0.0, 0.17, false),
];
const LORD: [Hitbox; 6] = [
    hb(0.0, 2.1, 0.03, 0.2, true),
    hb(0.0, 1.72, 0.0, 0.33, false),
    hb(0.0, 1.32, 0.0, 0.3, false),
    hb(0.0, 0.95, 0.0, 0.26, false),
    hb(0.0, 0.55, 0.0, 0.24, false),
    hb(0.0, 0.18, 0.0, 0.22, false),
];
const WOLF: [Hitbox; 5] = [
    hb(0.0, 0.86, 0.86, 0.19, true),
    hb(0.0, 0.66, 0.42, 0.3, false),
    hb(0.0, 0.68, -0.05, 0.28, false),
    hb(0.0, 0.66, -0.45, 0.26, false),
    hb(0.0, 0.3, 0.0, 0.2, false),
];
const DUMMY: [Hitbox; 4] = [hb(0.0, 1.75, 0.0, 0.18, true), hb(0.0, 1.32, 0.0, 0.3, false), hb(0.0, 0.98, 0.0, 0.3, false), hb(0.0, 0.5, 0.0, 0.12, false)];

impl CreatureKind {
    pub fn name(self) -> &'static str {
        match self {
            CreatureKind::Wolf => "Wolf",
            CreatureKind::Dummy => "Training Dummy",
            CreatureKind::Skeleton => "Skeleton",
            CreatureKind::SkeletonGuard => "Skeleton Guard",
            CreatureKind::SkeletonArcher => "Skeleton Archer",
            CreatureKind::SkeletonLord => "Barrow Lord",
        }
    }

    pub fn hitboxes(self) -> &'static [Hitbox] {
        match self {
            CreatureKind::Wolf => &WOLF,
            CreatureKind::Dummy => &DUMMY,
            CreatureKind::SkeletonLord => &LORD,
            _ => &HUMANOID,
        }
    }

    /// Rough center height and radius, for aiming helpers and the map.
    pub fn body(self) -> (f64, f64) {
        match self {
            CreatureKind::Wolf => (0.6, 0.65),
            CreatureKind::SkeletonLord => (1.3, 0.6),
            _ => (1.1, 0.45),
        }
    }

    pub fn is_skeleton(self) -> bool {
        matches!(self, CreatureKind::Skeleton | CreatureKind::SkeletonGuard | CreatureKind::SkeletonArcher | CreatureKind::SkeletonLord)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProjectileKind {
    Arrow,
    Bolt,
    Dart,
    Firebolt,
    Frost,
    Fear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PropKind {
    Crate,
    Pillar,
    Pine,
    Oak,
    Rock,
    Orb,
}

pub fn encode<T: Serialize>(msg: &T) -> Vec<u8> {
    postcard::to_stdvec(msg).expect("serialization cannot fail for protocol types")
}

pub fn decode<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Option<T> {
    postcard::from_bytes(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_roundtrip() {
        let snap = ServerMsg::Snapshot(Snapshot {
            tick: 42,
            time_of_day: 0.3,
            entities: vec![EntityState {
                id: 7,
                kind: EntityKind::Prop(PropKind::Pine),
                pos: DVec3::new(1.0, 2.0, 3.0),
                rot: Quat::IDENTITY,
                state: 0,
                hp: 255,
                level: 0,
            }],
        });
        let bytes = encode(&snap);
        let back: ServerMsg = decode(&bytes).unwrap();
        match back {
            ServerMsg::Snapshot(s) => {
                assert_eq!(s.tick, 42);
                assert_eq!(s.entities[0].kind, EntityKind::Prop(PropKind::Pine));
            }
            _ => panic!("wrong variant"),
        }
    }
}
