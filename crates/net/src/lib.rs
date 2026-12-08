pub mod local;
pub mod protocol;

pub use protocol::*;

pub type ClientId = u32;

pub enum ServerEvent {
    Connected(ClientId),
    Message(ClientId, ClientMsg),
    Disconnected(ClientId),
}

/// Host side of a connection layer. Local channels now, network sockets later.
pub trait ServerTransport: Send {
    fn poll(&mut self) -> Vec<ServerEvent>;
    fn send(&mut self, to: ClientId, msg: ServerMsg);
    fn clients(&self) -> Vec<ClientId>;
}

pub trait ClientTransport {
    fn poll(&mut self) -> Vec<ServerMsg>;
    fn send(&mut self, msg: ClientMsg);
    fn connected(&self) -> bool;
}
