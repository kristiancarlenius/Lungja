use glam::{DVec3, Quat};
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ClientMsg {
    Hello { version: u32, name: String },
    PlayerState { pos: DVec3, yaw: f32, pitch: f32 },
    Goodbye,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ServerMsg {
    Welcome { player: u64, tick_rate: u32, world: WorldInfo },
    Rejected { reason: String },
    Snapshot(Snapshot),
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EntityKind {
    Player,
    Prop(PropKind),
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
