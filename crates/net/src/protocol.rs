use glam::{DVec3, Quat, Vec3};
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 17;

/// The four kinds of quest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuestKind {
    /// Bring back something lost or stolen.
    Retrieve,
    /// Kill a foe or clear an enemy camp, stronghold or crypt.
    Slay,
    /// Carry a letter to someone in another town.
    Deliver,
    /// Fight in a battle between two factions at war, for the side you stand with.
    War,
}

impl QuestKind {
    pub fn name(self) -> &'static str {
        match self {
            QuestKind::Retrieve => "Retrieve",
            QuestKind::Slay => "Slay",
            QuestKind::Deliver => "Deliver",
            QuestKind::War => "War",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuestStage {
    /// Offered in a conversation, not taken yet.
    Offered,
    Active,
    /// The deed is done: go back to whoever gave the quest.
    Return,
    Done,
}

/// A quest as the player sees it in a conversation and in the journal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuestInfo {
    pub id: u32,
    pub kind: QuestKind,
    pub stage: QuestStage,
    pub title: String,
    /// Who gave it, and for whom: "Mira Ashford, smith in Oakvale, for the Iron Guild".
    pub giver: String,
    /// Why it matters: the people, places and history behind it.
    pub story: String,
    /// What to do now: "Clear Grimtooth Hideout (3 of 7 left)".
    pub objective: String,
    /// Where to go now, on the ground (x, z), if anywhere.
    pub target: Option<[f64; 2]>,
    /// "Danger: Veteran", the tier of what you face.
    pub danger: u8,
    pub reward: String,
    /// The questline it is a chapter of: "The Fall of Grimtooth · part 2 of 4".
    #[serde(default)]
    pub line: Option<String>,
}

/// Weapon sets: six, each a left and a right hand.
pub const SETS: usize = 6;

/// Somewhere an item can be in the inventory, for drag and drop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Place {
    /// An item in the pack, by its place in the list.
    Bag(u16),
    /// An armor slot on the body, indexed like `sim::items::ArmorSlot::ALL`.
    Worn(u8),
    /// One hand of a weapon set. Hand 0 is left, 1 is right.
    Hand { set: u8, hand: u8 },
}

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
    /// `roll` is the bank of a player flying in Bird Form (0 otherwise); its `pitch` is then the body's.
    PlayerState { pos: DVec3, yaw: f32, pitch: f32, roll: f32, sprint: bool, crouch: bool, view_tick: f64 },
    /// Return to your own shape from an animal form.
    Unshift,
    /// Get off the horse, donkey or carriage you ride (getting on is `Interact` with it).
    Dismount,
    /// In the container you have open (a chest, a barrel, a corpse): take the item at this place in its list, take
    /// everything, or leave the item at this place in your pack. `Interact` opens one; walking off or this closes it.
    Take { index: u16 },
    TakeAll,
    Leave { index: u16 },
    CloseContainer,
    /// You landed (or a flying bird hit something) at this speed, m/s: the host decides how much it hurts.
    Fall { speed: f32 },
    Interact { entity: u64 },
    /// Mouse button for a hand went down or up. Hand 0 is left, 1 is right.
    Hand { hand: u8, down: bool },
    SelectSlot(u8),
    /// Take a quest offered in the current conversation.
    AcceptQuest(u32),
    /// Give up an active quest.
    AbandonQuest(u32),
    /// Save the world now.
    Save,
    Equip { slot: u8, hand: u8, item: Option<u16> },
    /// Put on an armor piece, or take off whatever is worn in that armor slot.
    Wear { slot: u8, item: Option<u16> },
    /// An item dragged from one place in the inventory to another, or off the grid (`None`).
    Move { from: Place, to: Option<Place> },
    Dodge,
    /// Start a conversation with a person.
    Talk { entity: u64 },
    /// What the person chose to do after their last line, from the talking player's model. The host decides.
    Said { entity: u64, acts: Vec<TalkAct> },
    /// The conversation is over; `memory` is the person's note about it, which may come a little later.
    TalkEnd { entity: u64, memory: Option<String> },
    Goodbye,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TalkAct {
    /// How much the player's words pleased (+) or offended (-) them, 1 to 5.
    Opinion(i8),
    End,
    /// Will not talk to this player for a while.
    Refuse,
    Flee,
    Attack,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TalkEvent {
    /// The person will talk: their opinion of the player and what they remember of earlier talks.
    /// `offers` are quests they have for the player; `news` are quest matters just settled with them (a letter
    /// handed over, a deed reported), for the dialog model to react to.
    Opened { entity: u64, npc: u32, opinion: i16, memories: Vec<String>, offers: Vec<QuestInfo>, news: Vec<String> },
    Refused { entity: u64, reason: String },
    /// The host ended it: the player walked off, or the person fled or attacked.
    Closed { entity: u64 },
    Opinion { entity: u64, opinion: i16 },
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
    Talk(TalkEvent),
    /// The player's quests and the story of their deeds, oldest first. Sent when anything changes.
    Journal { quests: Vec<QuestInfo>, story: Vec<String> },
    /// Something burst at a place (a fireball, a meteor), `radius` meters across its reach.
    Burst { kind: BurstKind, at: DVec3, radius: f32 },
    /// The container you have open and what is in it, sent when it opens and after every change; None when it
    /// closes.
    Container(Option<ContainerView>),
}

/// A chest, barrel or corpse being looted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContainerView {
    pub entity: u64,
    /// "Chest", "Barrel", "Orc Warrior".
    pub name: String,
    pub items: Vec<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum GameEvent {
    /// You hit something.
    Hit { target: u64, damage: f32, head: bool, kill: bool, blocked: bool, stagger: bool, sneak: bool },
    /// You turned an attack aside with a well timed block.
    Parry { attacker: u64 },
    /// Something hit you.
    Hurt { damage: f32, blocked: bool },
    Xp { amount: u32 },
    LevelUp { level: u32 },
    /// A skill went up. `skill` is the index into `sim::items::Skill::ALL`.
    SkillUp { skill: u8, level: u8 },
    Loot { items: Vec<u16> },
    /// Some loot did not fit in the pack and was left where it was.
    PackFull { left: Vec<u16> },
    /// A quest moved on: taken, a step done, finished.
    Quest { title: String, news: String },
    /// Something happened in the world that everyone hears of (a war declared).
    Tidings { text: String },
    /// The world was saved (or saving failed).
    Saved { ok: bool },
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
    pub loadouts: [[Option<u16>; 2]; SETS],
    pub dead: bool,
    /// Seconds of red flash left after taking damage.
    pub hurt: f32,
    pub level: u32,
    pub xp: u32,
    pub xp_next: u32,
    pub armor: f32,
    /// Pack slots, row by row: at least `PACK`, more with the all-items dev option.
    pub bag: Vec<Option<u16>>,
    pub worn: [Option<u16>; 5],
    pub health_regen: f32,
    pub stamina_regen: f32,
    pub mana_regen: f32,
    /// Skill levels and progress to the next level, indexed like `sim::items::Skill::ALL`.
    pub skills: [u8; 19],
    pub skill_progress: [f32; 19],
    /// Something hostile has noticed you (for the sneaking eye).
    pub seen: bool,
    /// Armor from a ward (already in `armor`), and the seconds it has left.
    pub ward: f32,
    pub ward_left: f32,
    /// The animal form you are in (Druidry), if any.
    pub form: Option<Form>,
    /// What you ride (its entity id and kind), if anything.
    pub mount: Option<(u64, CreatureKind)>,
    /// Kilograms carried (pack and worn) and how much you can carry; more and you are over-encumbered.
    pub load: f32,
    pub capacity: f32,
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
/// Under the ground (serpent worms): only a mound shows.
pub const FLAG_BURROW: u16 = 512;
/// Rushing at its target (assassins, charging beasts).
pub const FLAG_DASH: u16 = 1024;
/// A person in a conversation.
pub const FLAG_TALKING: u16 = 2048;
/// Players: the animal form (Druidry) in two bits, 0 for their own shape; see `form_flags`.
const FORM_SHIFT: u16 = 12;
/// Players: what they ride in two bits (see `mount_flags`); they are drawn on it, not on their own.
const MOUNT_SHIFT: u16 = 14;
/// Horses, donkeys and carriages: someone rides or drives it (a player, or a coach's coachman).
pub const FLAG_RIDDEN: u16 = 4096;
/// Horses and donkeys: head down, grazing.
pub const FLAG_GRAZE: u16 = 8192;
/// A corpse with something on it to take.
pub const FLAG_LOOT: u16 = 16384;

/// What a player rides, as snapshot state bits.
pub fn mount_flags(kind: Option<CreatureKind>) -> u16 {
    (match kind {
        Some(CreatureKind::Horse) => 1,
        Some(CreatureKind::Donkey) => 2,
        Some(CreatureKind::Carriage) => 3,
        _ => 0,
    }) << MOUNT_SHIFT
}

/// What a player rides, from snapshot state.
pub fn mount_of(state: u16) -> Option<CreatureKind> {
    match (state >> MOUNT_SHIFT) & 3 {
        1 => Some(CreatureKind::Horse),
        2 => Some(CreatureKind::Donkey),
        3 => Some(CreatureKind::Carriage),
        _ => None,
    }
}

/// The animals a druid can turn into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Form {
    Bear,
    Wolf,
    /// Flies (see `sim::flight`).
    Bird,
}

impl Form {
    pub fn name(self) -> &'static str {
        match self {
            Form::Bear => "Bear",
            Form::Wolf => "Wolf",
            Form::Bird => "Bird",
        }
    }

    /// The creature it is drawn as.
    pub fn kind(self) -> CreatureKind {
        match self {
            Form::Bear => CreatureKind::Bear,
            Form::Wolf => CreatureKind::Wolf,
            Form::Bird => CreatureKind::Bird,
        }
    }
}

/// A player's form as snapshot state bits.
pub fn form_flags(form: Option<Form>) -> u16 {
    (match form {
        None => 0,
        Some(Form::Bear) => 1,
        Some(Form::Wolf) => 2,
        Some(Form::Bird) => 3,
    }) << FORM_SHIFT
}

/// A player's form from snapshot state.
pub fn form_of(state: u16) -> Option<Form> {
    match (state >> FORM_SHIFT) & 3 {
        1 => Some(Form::Bear),
        2 => Some(Form::Wolf),
        3 => Some(Form::Bird),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EntityKind {
    Player,
    Door,
    Prop(PropKind),
    Creature(CreatureKind),
    Projectile(ProjectileKind),
    Chest,
    /// A named person of the world (index into the society's characters).
    Person(u32),
    /// A barrel that can be searched (the town draws the barrel itself).
    Barrel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreatureKind {
    Wolf,
    Dummy,
    Skeleton,
    SkeletonGuard,
    SkeletonArcher,
    SkeletonLord,
    DireWolf,
    Bear,
    PolarBear,
    Rat,
    GiantRat,
    Pixie,
    Ghoul,
    Troll(TrollAge),
    Dragon(Breed),
    Serpent,
    /// A large bird of prey: what a druid in Bird Form looks like.
    Bird,
    /// Ridden (see `sim::steeds`).
    Horse,
    Donkey,
    /// A coach drawn by two horses, driven from its box.
    Carriage,
    /// A person of one of the playable races, fighting as a warrior, mage or assassin.
    Fighter(Race, Class),
    /// A guardian the Seraphine left in their ruins: tall, pale, armored, with a greatsword.
    Warden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrollAge {
    Young,
    Teen,
    Adult,
    King,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Breed {
    Ruby,
    Emerald,
    Sapphire,
    Golden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Race {
    Human,
    Dwarf,
    Elf,
    Orc,
    Goblin,
}

impl Race {
    pub const ALL: [Race; 5] = [Race::Human, Race::Dwarf, Race::Elf, Race::Orc, Race::Goblin];

    pub fn name(self) -> &'static str {
        match self {
            Race::Human => "Human",
            Race::Dwarf => "Dwarf",
            Race::Elf => "Elf",
            Race::Orc => "Orc",
            Race::Goblin => "Goblin",
        }
    }

    /// Standing height and how broad they are, against a man.
    pub fn build(self) -> (f32, f32) {
        match self {
            Race::Human => (1.8, 1.0),
            Race::Dwarf => (1.4, 1.25),
            Race::Elf => (1.9, 0.92),
            Race::Orc => (2.0, 1.15),
            Race::Goblin => (1.1, 0.95),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Class {
    Warrior,
    Mage,
    Assassin,
}

impl Class {
    pub const ALL: [Class; 3] = [Class::Warrior, Class::Mage, Class::Assassin];

    pub fn name(self) -> &'static str {
        match self {
            Class::Warrior => "Warrior",
            Class::Mage => "Mage",
            Class::Assassin => "Assassin",
        }
    }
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

impl Hitbox {
    pub fn new(center: Vec3, radius: f32, head: bool) -> Hitbox {
        Hitbox { center, radius, head }
    }
}

/// Hitboxes fitted to the models (by the game, as it loads them), used instead of the hand placed ones below.
static FITTED: std::sync::OnceLock<std::sync::RwLock<std::collections::HashMap<CreatureKind, &'static [Hitbox]>>> = std::sync::OnceLock::new();

/// Replaces a kind's hitboxes with ones fitted to its model, in its frame and units (before `scale`).
pub fn fit_hitboxes(kind: CreatureKind, boxes: Vec<Hitbox>) {
    if boxes.is_empty() {
        return;
    }
    let map = FITTED.get_or_init(Default::default);
    if let Ok(mut m) = map.write()
        && !m.contains_key(&kind)
    {
        m.insert(kind, Box::leak(boxes.into_boxed_slice()));
    }
}

/// Whether a kind's hitboxes were fitted to its model.
pub fn hitboxes_fitted(kind: CreatureKind) -> bool {
    FITTED.get().and_then(|m| m.read().ok().map(|m| m.contains_key(&kind))).unwrap_or(false)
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
const BEAR: [Hitbox; 6] = [
    hb(0.0, 1.0, 1.05, 0.26, true),
    hb(0.0, 1.0, 0.6, 0.42, false),
    hb(0.0, 1.0, 0.05, 0.48, false),
    hb(0.0, 0.92, -0.5, 0.44, false),
    hb(0.0, 0.4, 0.4, 0.28, false),
    hb(0.0, 0.4, -0.45, 0.28, false),
];
const RAT: [Hitbox; 4] = [hb(0.0, 0.42, 0.75, 0.16, true), hb(0.0, 0.42, 0.35, 0.26, false), hb(0.0, 0.4, -0.1, 0.28, false), hb(0.0, 0.2, 0.1, 0.18, false)];
const PIXIE: [Hitbox; 3] = [hb(0.0, 1.78, 0.0, 0.09, true), hb(0.0, 1.6, 0.0, 0.12, false), hb(0.0, 1.45, 0.0, 0.1, false)];
const TROLL: [Hitbox; 6] = [
    hb(0.0, 1.6, 0.12, 0.2, true),
    hb(0.0, 1.32, 0.05, 0.34, false),
    hb(0.0, 0.98, 0.0, 0.36, false),
    hb(0.0, 0.62, 0.0, 0.28, false),
    hb(0.0, 0.3, 0.0, 0.24, false),
    hb(0.42, 1.0, 0.15, 0.2, false),
];
const DRAGON: [Hitbox; 9] = [
    hb(0.0, 3.4, 4.3, 0.55, true),
    hb(0.0, 3.0, 3.3, 0.5, false),
    hb(0.0, 2.5, 2.3, 0.65, false),
    hb(0.0, 2.0, 1.1, 1.05, false),
    hb(0.0, 2.0, -0.4, 1.1, false),
    hb(0.0, 1.7, -1.9, 0.75, false),
    hb(0.0, 1.3, -3.2, 0.5, false),
    hb(0.0, 0.9, -4.4, 0.35, false),
    hb(0.0, 0.7, 0.4, 0.7, false),
];
const SERPENT: [Hitbox; 6] = [
    hb(0.0, 3.3, 0.6, 0.45, true),
    hb(0.0, 2.7, 0.3, 0.5, false),
    hb(0.0, 2.0, 0.0, 0.55, false),
    hb(0.0, 1.3, -0.2, 0.58, false),
    hb(0.0, 0.6, -0.3, 0.6, false),
    hb(0.0, 0.0, -0.4, 0.6, false),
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
            CreatureKind::DireWolf => "Dire Wolf",
            CreatureKind::Bear => "Bear",
            CreatureKind::PolarBear => "Polar Bear",
            CreatureKind::Rat => "Large Rat",
            CreatureKind::GiantRat => "Giant Rat",
            CreatureKind::Pixie => "Pixie",
            CreatureKind::Ghoul => "Ghoul",
            CreatureKind::Troll(TrollAge::Young) => "Young Troll",
            CreatureKind::Troll(TrollAge::Teen) => "Troll",
            CreatureKind::Troll(TrollAge::Adult) => "Great Troll",
            CreatureKind::Troll(TrollAge::King) => "Troll King",
            CreatureKind::Dragon(Breed::Ruby) => "Ruby Dragon",
            CreatureKind::Dragon(Breed::Emerald) => "Emerald Dragon",
            CreatureKind::Dragon(Breed::Sapphire) => "Sapphire Dragon",
            CreatureKind::Dragon(Breed::Golden) => "Golden Dragon",
            CreatureKind::Serpent => "Serpent Worm",
            CreatureKind::Bird => "Bird",
            CreatureKind::Horse => "Horse",
            CreatureKind::Donkey => "Donkey",
            CreatureKind::Carriage => "Carriage",
            CreatureKind::Warden => "Seraph Warden",
            CreatureKind::Fighter(race, class) => match (race, class) {
                (Race::Human, Class::Warrior) => "Human Warrior",
                (Race::Human, Class::Mage) => "Human Mage",
                (Race::Human, Class::Assassin) => "Human Assassin",
                (Race::Dwarf, Class::Warrior) => "Dwarf Warrior",
                (Race::Dwarf, Class::Mage) => "Dwarf Runecaster",
                (Race::Dwarf, Class::Assassin) => "Dwarf Assassin",
                (Race::Elf, Class::Warrior) => "Elf Bladedancer",
                (Race::Elf, Class::Mage) => "Elf Mage",
                (Race::Elf, Class::Assassin) => "Elf Assassin",
                (Race::Orc, Class::Warrior) => "Orc Warrior",
                (Race::Orc, Class::Mage) => "Orc Shaman",
                (Race::Orc, Class::Assassin) => "Orc Assassin",
                (Race::Goblin, Class::Warrior) => "Goblin Warrior",
                (Race::Goblin, Class::Mage) => "Goblin Hexer",
                (Race::Goblin, Class::Assassin) => "Goblin Cutthroat",
            },
        }
    }

    /// How much bigger than its hitboxes' base size it is.
    pub fn scale(self) -> f32 {
        match self {
            CreatureKind::DireWolf => 1.35,
            CreatureKind::Donkey => 0.78,
            CreatureKind::PolarBear => 1.15,
            CreatureKind::GiantRat => 2.4,
            CreatureKind::Troll(TrollAge::Young) => 1.15,
            CreatureKind::Troll(TrollAge::Teen) => 2.0,
            CreatureKind::Troll(TrollAge::Adult) => 3.3,
            CreatureKind::Troll(TrollAge::King) => 4.5,
            CreatureKind::Dragon(Breed::Golden) => 1.3,
            CreatureKind::Warden => 2.3 / 1.85,
            CreatureKind::Fighter(race, _) => race.build().0 / 1.8,
            _ => 1.0,
        }
    }

    /// How far its hitboxes reach from its position, for quick distance checks.
    pub fn extent(self) -> f64 {
        let r = self.hitboxes().iter().map(|h| h.center.length() + h.radius).fold(0.0, f32::max);
        (r * self.scale()) as f64
    }

    pub fn hitboxes(self) -> &'static [Hitbox] {
        if let Some(fitted) = FITTED.get().and_then(|m| m.read().ok().and_then(|m| m.get(&self).copied())) {
            return fitted;
        }
        match self {
            CreatureKind::Wolf | CreatureKind::DireWolf => &WOLF,
            CreatureKind::Bear | CreatureKind::PolarBear => &BEAR,
            CreatureKind::Rat | CreatureKind::GiantRat => &RAT,
            CreatureKind::Pixie => &PIXIE,
            CreatureKind::Troll(_) => &TROLL,
            CreatureKind::Dragon(_) => &DRAGON,
            CreatureKind::Serpent => &SERPENT,
            CreatureKind::Dummy => &DUMMY,
            CreatureKind::SkeletonLord => &LORD,
            _ => &HUMANOID,
        }
    }

    /// Rough center height and radius, for aiming helpers and the map.
    pub fn body(self) -> (f64, f64) {
        let s = self.scale() as f64;
        match self {
            CreatureKind::Wolf | CreatureKind::DireWolf => (0.6 * s, 0.65 * s),
            CreatureKind::Bear | CreatureKind::PolarBear => (0.9 * s, 0.9 * s),
            CreatureKind::Rat | CreatureKind::GiantRat => (0.35 * s, 0.4 * s),
            CreatureKind::Pixie => (1.6, 0.2),
            CreatureKind::Troll(_) => (1.0 * s, 0.5 * s),
            CreatureKind::Dragon(_) => (2.0 * s, 2.5 * s),
            CreatureKind::Serpent => (1.8, 0.7),
            CreatureKind::SkeletonLord => (1.3, 0.6),
            _ => (1.1 * s, 0.45 * s),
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
    /// A pixie's sting of light.
    Spark,
    /// A player's ball of fire, bursting where it hits.
    Fireball,
    /// A player's heavy cone of ice.
    IceCone,
    /// One of a spray of small stones.
    Stone,
    /// A burning rock falling from the sky.
    Meteor,
    /// A ball of wind that throws things back.
    Wind,
}

/// A burst everyone near sees: a fireball's, a meteor's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BurstKind {
    Fire,
    Meteor,
    /// A gust from a wind ball.
    Wind,
    /// Healing light, on someone or around a caster.
    Heal,
    /// A ward settling on someone or around a caster.
    Ward,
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
