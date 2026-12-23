//! Error types for the NexHost Engine.

use thiserror::Error;

/// Result type alias for engine operations.
pub type Result<T> = std::result::Result<T, EngineError>;

/// Top-level engine error.
#[derive(Error, Debug)]
pub enum EngineError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Protocol error: {0}")]
    Protocol(#[from] ProtocolError),

    #[error("Crypto error: {0}")]
    Crypto(#[from] CryptoError),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("Internal error: {0}")]
    Internal(String),

    #[error("Connection closed")]
    ConnectionClosed,

    #[error("Invalid protocol version: expected {expected}, got {got}")]
    InvalidProtocolVersion { expected: i32, got: i32 },
}

impl From<String> for EngineError {
    fn from(s: String) -> Self {
        EngineError::Internal(s)
    }
}

/// Protocol-specific errors.
#[derive(Error, Debug)]
pub enum ProtocolError {
    #[error("Invalid packet ID: {0}")]
    InvalidPacketId(i32),

    #[error("Invalid VarInt: {0}")]
    InvalidVarInt(String),

    #[error("Invalid VarLong: {0}")]
    InvalidVarLong(String),

    #[error("Unexpected end of stream")]
    UnexpectedEof,

    #[error("Unknown packet: state={state:?}, id={id}")]
    UnknownPacket { state: ConnectionState, id: i32 },

    #[error("Packet too large: {0} bytes (max {1})")]
    PacketTooLarge(usize, usize),

    #[error("Invalid UTF-8 in string")]
    InvalidUtf8,
}

/// Connection protocol state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    Handshake,
    Status,
    Login,
    Configuration,
    Play,
    Closed,
}

impl std::fmt::Display for ConnectionState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectionState::Handshake => write!(f, "handshake"),
            ConnectionState::Status => write!(f, "status"),
            ConnectionState::Login => write!(f, "login"),
            ConnectionState::Configuration => write!(f, "configuration"),
            ConnectionState::Play => write!(f, "play"),
            ConnectionState::Closed => write!(f, "closed"),
        }
    }
}

/// Cryptographic errors.
#[derive(Error, Debug)]
pub enum CryptoError {
    #[error("RSA error: {0}")]
    Rsa(String),

    #[error("AES error: {0}")]
    Aes(String),

    #[error("Invalid shared secret length")]
    InvalidSharedSecretLength,
}
