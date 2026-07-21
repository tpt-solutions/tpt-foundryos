//! OPC-UA TCP transport layer.
//!
//! Provides binary message framing and a TCP server for real OPC-UA
//! interop. Behind the `tcp` feature flag.

pub mod framing;
pub mod server;

pub use framing::{
    AcknowledgeMessage, ChunkHeader, ErrorMessage, FramingError, HelloMessage,
    MSG_TYPE_ACK, MSG_TYPE_ERR, MSG_TYPE_HELO, MSG_TYPE_MSG, PROTOCOL_VERSION,
};
pub use server::{OpcuaTcpServer, ServerConfig};
