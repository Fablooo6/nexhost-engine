use crate::player::Position;
use crate::protocol::versions::v1_20_1::packets::Property;
use std::sync::Arc;
use tokio::sync::broadcast;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub enum PlayerEvent {
    Join {
        uuid: Uuid,
        username: String,
        entity_id: i32,
        position: Position,
        properties: Vec<Property>,
    },
    Move {
        uuid: Uuid,
        entity_id: i32,
        position: Position,
    },
    Leave {
        uuid: Uuid,
        entity_id: i32,
    },
    Chat {
        uuid: Uuid,
        username: String,
        message: String,
    },
    SwingArm {
        uuid: Uuid,
        entity_id: i32,
        hand: i32,
    },
    EntityAction {
        uuid: Uuid,
        entity_id: i32,
        action_id: i32,
    },
    BlockBroken {
        digger_uuid: Uuid,
        position: (i32, i32, i32),
        old_state: u32,
        new_state: u32,
    },
}

pub type EventSender = broadcast::Sender<PlayerEvent>;
pub type EventReceiver = broadcast::Receiver<PlayerEvent>;

pub fn create_event_channel() -> (EventSender, EventReceiver) {
    broadcast::channel(1024)
}

pub trait EventBroadcaster: Send + Sync {
    fn send_join(&self, uuid: Uuid, username: String, entity_id: i32, position: Position, properties: Vec<Property>) -> Result<(), broadcast::error::SendError<PlayerEvent>>;
    fn send_move(&self, uuid: Uuid, entity_id: i32, position: Position) -> Result<(), broadcast::error::SendError<PlayerEvent>>;
    fn send_leave(&self, uuid: Uuid, entity_id: i32) -> Result<(), broadcast::error::SendError<PlayerEvent>>;
    fn send_chat(&self, uuid: Uuid, username: String, message: String) -> Result<(), broadcast::error::SendError<PlayerEvent>>;
    fn send_swing_arm(&self, uuid: Uuid, entity_id: i32, hand: i32) -> Result<(), broadcast::error::SendError<PlayerEvent>>;
    fn send_entity_action(&self, uuid: Uuid, entity_id: i32, action_id: i32) -> Result<(), broadcast::error::SendError<PlayerEvent>>;
    fn send_block_broken(&self, digger_uuid: Uuid, position: (i32, i32, i32), old_state: u32, new_state: u32) -> Result<(), broadcast::error::SendError<PlayerEvent>>;
    fn subscribe(&self) -> EventReceiver;
}

impl EventBroadcaster for EventSender {
    fn send_join(&self, uuid: Uuid, username: String, entity_id: i32, position: Position, properties: Vec<Property>) -> Result<(), broadcast::error::SendError<PlayerEvent>> {
        self.send(PlayerEvent::Join {
            uuid,
            username,
            entity_id,
            position,
            properties,
        }).map(|_| ())
    }

    fn send_move(&self, uuid: Uuid, entity_id: i32, position: Position) -> Result<(), broadcast::error::SendError<PlayerEvent>> {
        self.send(PlayerEvent::Move {
            uuid,
            entity_id,
            position,
        }).map(|_| ())
    }

    fn send_leave(&self, uuid: Uuid, entity_id: i32) -> Result<(), broadcast::error::SendError<PlayerEvent>> {
        self.send(PlayerEvent::Leave { uuid, entity_id }).map(|_| ())
    }

    fn send_chat(&self, uuid: Uuid, username: String, message: String) -> Result<(), broadcast::error::SendError<PlayerEvent>> {
        self.send(PlayerEvent::Chat { uuid, username, message }).map(|_| ())
    }

    fn send_swing_arm(&self, uuid: Uuid, entity_id: i32, hand: i32) -> Result<(), broadcast::error::SendError<PlayerEvent>> {
        self.send(PlayerEvent::SwingArm { uuid, entity_id, hand }).map(|_| ())
    }

    fn send_entity_action(&self, uuid: Uuid, entity_id: i32, action_id: i32) -> Result<(), broadcast::error::SendError<PlayerEvent>> {
        self.send(PlayerEvent::EntityAction { uuid, entity_id, action_id }).map(|_| ())
    }

    fn send_block_broken(&self, digger_uuid: Uuid, position: (i32, i32, i32), old_state: u32, new_state: u32) -> Result<(), broadcast::error::SendError<PlayerEvent>> {
        self.send(PlayerEvent::BlockBroken { digger_uuid, position, old_state, new_state }).map(|_| ())
    }

    fn subscribe(&self) -> EventReceiver {
        broadcast::Sender::subscribe(self)
    }
}

impl EventBroadcaster for Arc<EventSender> {
    fn send_join(&self, uuid: Uuid, username: String, entity_id: i32, position: Position, properties: Vec<Property>) -> Result<(), broadcast::error::SendError<PlayerEvent>> {
        self.send(PlayerEvent::Join {
            uuid,
            username,
            entity_id,
            position,
            properties,
        }).map(|_| ())
    }

    fn send_move(&self, uuid: Uuid, entity_id: i32, position: Position) -> Result<(), broadcast::error::SendError<PlayerEvent>> {
        self.send(PlayerEvent::Move {
            uuid,
            entity_id,
            position,
        }).map(|_| ())
    }

    fn send_leave(&self, uuid: Uuid, entity_id: i32) -> Result<(), broadcast::error::SendError<PlayerEvent>> {
        self.send(PlayerEvent::Leave { uuid, entity_id }).map(|_| ())
    }

    fn send_chat(&self, uuid: Uuid, username: String, message: String) -> Result<(), broadcast::error::SendError<PlayerEvent>> {
        self.send(PlayerEvent::Chat { uuid, username, message }).map(|_| ())
    }

    fn send_swing_arm(&self, uuid: Uuid, entity_id: i32, hand: i32) -> Result<(), broadcast::error::SendError<PlayerEvent>> {
        self.send(PlayerEvent::SwingArm { uuid, entity_id, hand }).map(|_| ())
    }

    fn send_entity_action(&self, uuid: Uuid, entity_id: i32, action_id: i32) -> Result<(), broadcast::error::SendError<PlayerEvent>> {
        self.send(PlayerEvent::EntityAction { uuid, entity_id, action_id }).map(|_| ())
    }

    fn send_block_broken(&self, digger_uuid: Uuid, position: (i32, i32, i32), old_state: u32, new_state: u32) -> Result<(), broadcast::error::SendError<PlayerEvent>> {
        self.send(PlayerEvent::BlockBroken { digger_uuid, position, old_state, new_state }).map(|_| ())
    }

    fn subscribe(&self) -> EventReceiver {
        broadcast::Sender::subscribe(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::Position;

    #[test]
    fn test_event_channel() {
        let (tx, mut rx) = create_event_channel();
        let pos = Position::default();
        let uuid = Uuid::new_v4();

        tx.send_join(uuid, "TestPlayer".to_string(), 1, pos, Vec::new()).unwrap();
        let event = rx.blocking_recv().unwrap();
        assert!(matches!(event, PlayerEvent::Join { .. }));

        tx.send_move(uuid, 1, pos).unwrap();
        let event = rx.blocking_recv().unwrap();
        assert!(matches!(event, PlayerEvent::Move { .. }));

        tx.send_leave(uuid, 1).unwrap();
        let event = rx.blocking_recv().unwrap();
        assert!(matches!(event, PlayerEvent::Leave { .. }));
    }

    #[test]
    fn test_multiple_subscribers() {
        let (tx, mut rx1) = create_event_channel();
        let mut rx2 = tx.subscribe();
        let pos = Position::default();
        let uuid = Uuid::new_v4();

        tx.send_join(uuid, "Test".to_string(), 1, pos, Vec::new()).unwrap();
        let _ = rx1.blocking_recv().unwrap();
        let _ = rx2.blocking_recv().unwrap();
    }
}