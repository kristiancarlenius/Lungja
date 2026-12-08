use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use crate::{ClientId, ClientMsg, ClientTransport, ServerEvent, ServerMsg, ServerTransport};

/// In-process transport used for single player. Messages are passed by value,
/// so nothing is serialized, but the host and client still only talk through messages.
pub fn pair() -> (LocalServer, LocalClient) {
    let (to_server, from_client) = channel();
    let (to_client, from_server) = channel();
    let server = LocalServer { id: 1, rx: from_client, tx: to_client, announced: false, alive: true };
    let client = LocalClient { rx: from_server, tx: to_server, alive: true };
    (server, client)
}

pub struct LocalServer {
    id: ClientId,
    rx: Receiver<ClientMsg>,
    tx: Sender<ServerMsg>,
    announced: bool,
    alive: bool,
}

impl ServerTransport for LocalServer {
    fn poll(&mut self) -> Vec<ServerEvent> {
        let mut out = Vec::new();
        if !self.alive {
            return out;
        }
        if !self.announced {
            self.announced = true;
            out.push(ServerEvent::Connected(self.id));
        }
        loop {
            match self.rx.try_recv() {
                Ok(msg) => out.push(ServerEvent::Message(self.id, msg)),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.alive = false;
                    out.push(ServerEvent::Disconnected(self.id));
                    break;
                }
            }
        }
        out
    }

    fn send(&mut self, to: ClientId, msg: ServerMsg) {
        if to == self.id && self.alive {
            let _ = self.tx.send(msg);
        }
    }

    fn clients(&self) -> Vec<ClientId> {
        if self.alive { vec![self.id] } else { vec![] }
    }
}

pub struct LocalClient {
    rx: Receiver<ServerMsg>,
    tx: Sender<ClientMsg>,
    alive: bool,
}

impl ClientTransport for LocalClient {
    fn poll(&mut self) -> Vec<ServerMsg> {
        let mut out = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok(msg) => out.push(msg),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.alive = false;
                    break;
                }
            }
        }
        out
    }

    fn send(&mut self, msg: ClientMsg) {
        if self.tx.send(msg).is_err() {
            self.alive = false;
        }
    }

    fn connected(&self) -> bool {
        self.alive
    }
}
