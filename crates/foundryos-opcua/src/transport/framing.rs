//! OPC-UA binary message framing over TCP.
//!
//! Implements the OPC-UA Hello/Acknowledge handshake and message chunk framing
//! per Part 6, §7.1 of the OPC-UA specification.
//!
//! The framing layer handles:
//! - **Hello/Acknowledge** exchange during connection setup
//! - **Message chunk** header parsing and assembly
//! - **Message types**: Hello (HELF), Acknowledge (ACKF), Error (ERRF), Message (MSGF)
//!
//! All multi-byte fields are little-endian per the OPC-UA spec.

use std::io;

/// OPC-UA message type identifiers (4 bytes, ASCII).
pub const MSG_TYPE_HELO: [u8; 4] = *b"HELF";
pub const MSG_TYPE_ACK: [u8; 4] = *b"ACKF";
pub const MSG_TYPE_ERR: [u8; 4] = *b"ERRF";
pub const MSG_TYPE_MSG: [u8; 4] = *b"MSGF";

/// Current OPC-UA protocol version.
pub const PROTOCOL_VERSION: u32 = 0;

// ---------------------------------------------------------------------------
// Hello message (client → server)
// ---------------------------------------------------------------------------

/// A parsed OPC-UA Hello message.
#[derive(Debug, Clone)]
pub struct HelloMessage {
    pub protocol_version: u32,
    pub endpoint_url: String,
    pub receive_buffer_size: u32,
    pub send_buffer_size: u32,
    pub max_message_size: u32,
    pub max_chunk_count: u32,
}

impl HelloMessage {
    /// Encode a Hello message into bytes (including the 8-byte header).
    pub fn encode(&self) -> Vec<u8> {
        let url_bytes = self.endpoint_url.as_bytes();
        let url_len = url_bytes.len() as u32;
        // Header: msg_type(4) + chunk_type(1) + message_size(4) + protocol_version(4)
        // + receive_buffer_size(4) + send_buffer_size(4) + max_message_size(4) + max_chunk_count(4)
        // + endpoint_url_length(4) + endpoint_url(...)
        let total = 4 + 1 + 4 + 4 + 4 + 4 + 4 + 4 + 4 + url_len as usize;
        let mut buf = Vec::with_capacity(total);

        // Message type + chunk type
        buf.extend_from_slice(&MSG_TYPE_HELO);
        buf.push(b'C'); // Final chunk

        // Message size
        buf.extend_from_slice(&(total as u32).to_le_bytes());
        // Protocol version
        buf.extend_from_slice(&self.protocol_version.to_le_bytes());
        // Receive buffer size
        buf.extend_from_slice(&self.receive_buffer_size.to_le_bytes());
        // Send buffer size
        buf.extend_from_slice(&self.send_buffer_size.to_le_bytes());
        // Max message size
        buf.extend_from_slice(&self.max_message_size.to_le_bytes());
        // Max chunk count
        buf.extend_from_slice(&self.max_chunk_count.to_le_bytes());
        // Endpoint URL length + URL
        buf.extend_from_slice(&url_len.to_le_bytes());
        buf.extend_from_slice(url_bytes);

        buf
    }

    /// Decode a Hello message from the payload (everything after the 8-byte header).
    pub fn decode(payload: &[u8]) -> Result<Self, FramingError> {
        if payload.len() < 20 {
            return Err(FramingError::TooShort);
        }
        let protocol_version = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
        let receive_buffer_size = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
        let send_buffer_size = u32::from_le_bytes([payload[8], payload[9], payload[10], payload[11]]);
        let max_message_size = u32::from_le_bytes([payload[12], payload[13], payload[14], payload[15]]);
        let max_chunk_count = u32::from_le_bytes([payload[16], payload[17], payload[18], payload[19]]);

        let url_len = if payload.len() >= 24 {
            u32::from_le_bytes([payload[20], payload[21], payload[22], payload[23]]) as usize
        } else {
            0
        };

        let url_start = 24;
        let url_end = url_start + url_len;
        if url_end > payload.len() {
            return Err(FramingError::TooShort);
        }

        let endpoint_url = std::str::from_utf8(&payload[url_start..url_end])
            .map_err(|_| FramingError::InvalidUtf8)?
            .to_string();

        Ok(HelloMessage {
            protocol_version,
            endpoint_url,
            receive_buffer_size,
            send_buffer_size,
            max_message_size,
            max_chunk_count,
        })
    }
}

// ---------------------------------------------------------------------------
// Acknowledge message (server → client)
// ---------------------------------------------------------------------------

/// A parsed OPC-UA Acknowledge message.
#[derive(Debug, Clone)]
pub struct AcknowledgeMessage {
    pub protocol_version: u32,
    pub receive_buffer_size: u32,
    pub send_buffer_size: u32,
    pub max_message_size: u32,
    pub max_chunk_count: u32,
}

impl AcknowledgeMessage {
    /// Encode an Acknowledge message into bytes.
    pub fn encode(&self) -> Vec<u8> {
        // Header(9: msg_type[4] + chunk_type[1] + message_size[4])
        // + protocol_version(4) + receive_buffer_size(4) + send_buffer_size(4)
        // + max_message_size(4) + max_chunk_count(4)
        let total = 9 + 4 + 4 + 4 + 4 + 4;
        let mut buf = Vec::with_capacity(total);

        buf.extend_from_slice(&MSG_TYPE_ACK);
        buf.push(b'C');
        buf.extend_from_slice(&(total as u32).to_le_bytes());
        buf.extend_from_slice(&self.protocol_version.to_le_bytes());
        buf.extend_from_slice(&self.receive_buffer_size.to_le_bytes());
        buf.extend_from_slice(&self.send_buffer_size.to_le_bytes());
        buf.extend_from_slice(&self.max_message_size.to_le_bytes());
        buf.extend_from_slice(&self.max_chunk_count.to_le_bytes());

        buf
    }
}

// ---------------------------------------------------------------------------
// Error message (server → client)
// ---------------------------------------------------------------------------

/// A parsed OPC-UA Error message.
#[derive(Debug, Clone)]
pub struct ErrorMessage {
    pub error_code: u32,
    pub reason: String,
}

impl ErrorMessage {
    /// Encode an Error message into bytes.
    pub fn encode(&self) -> Vec<u8> {
        let reason_bytes = self.reason.as_bytes();
        let reason_len = reason_bytes.len() as u32;
        let total = 9 + 4 + 4 + reason_len as usize;
        let mut buf = Vec::with_capacity(total);

        buf.extend_from_slice(&MSG_TYPE_ERR);
        buf.push(b'C');
        buf.extend_from_slice(&(total as u32).to_le_bytes());
        buf.extend_from_slice(&self.error_code.to_le_bytes());
        buf.extend_from_slice(&reason_len.to_le_bytes());
        buf.extend_from_slice(reason_bytes);

        buf
    }
}

// ---------------------------------------------------------------------------
// Message chunk header
// ---------------------------------------------------------------------------

/// A parsed OPC-UA message chunk header.
#[derive(Debug, Clone)]
pub struct ChunkHeader {
    pub message_type: [u8; 4],
    pub chunk_type: u8,
    pub message_size: u32,
    pub secure_channel_id: u32,
    pub sequence_number: u32,
    pub request_id: u32,
}

impl ChunkHeader {
    /// Parse a chunk header from the beginning of a message.
    ///
    /// Returns the header and the number of bytes consumed (the header is
    /// variable-size depending on message type).
    pub fn parse(data: &[u8]) -> Result<(Self, usize), FramingError> {
        if data.len() < 8 {
            return Err(FramingError::TooShort);
        }

        let mut msg_type = [0u8; 4];
        msg_type.copy_from_slice(&data[0..4]);
        let chunk_type = data[4];
        let message_size = u32::from_le_bytes([data[5], data[6], data[7], data[8]]);

        // For MSG messages, there's a SecureConversationMessageSecurityHeader:
        //   secure_channel_id(4) + sequence_number(4) + request_id(4)
        let (secure_channel_id, sequence_number, request_id, header_end) = match &msg_type {
            t if *t == MSG_TYPE_MSG => {
                if data.len() < 20 {
                    return Err(FramingError::TooShort);
                }
                let scid = u32::from_le_bytes([data[9], data[10], data[11], data[12]]);
                let seq = u32::from_le_bytes([data[13], data[14], data[15], data[16]]);
                let req = u32::from_le_bytes([data[17], data[18], data[19], data[20]]);
                (scid, seq, req, 21)
            }
            _ => (0, 0, 0, 9),
        };

        Ok((
            ChunkHeader {
                message_type: msg_type,
                chunk_type,
                message_size,
                secure_channel_id,
                sequence_number,
                request_id,
            },
            header_end,
        ))
    }
}

// ---------------------------------------------------------------------------
// Framing errors
// ---------------------------------------------------------------------------

/// Errors during message framing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FramingError {
    /// Not enough data to parse the message.
    TooShort,
    /// Invalid UTF-8 in endpoint URL.
    InvalidUtf8,
    /// Unknown message type.
    UnknownMessageType([u8; 4]),
    /// Protocol version mismatch.
    ProtocolMismatch { expected: u32, got: u32 },
    /// IO error during read/write.
    Io(String),
}

impl From<io::Error> for FramingError {
    fn from(e: io::Error) -> Self {
        FramingError::Io(e.to_string())
    }
}

impl std::fmt::Display for FramingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FramingError::TooShort => write!(f, "message too short"),
            FramingError::InvalidUtf8 => write!(f, "invalid UTF-8 in endpoint URL"),
            FramingError::UnknownMessageType(t) => write!(f, "unknown message type: {:?}", t),
            FramingError::ProtocolMismatch { expected, got } => {
                write!(f, "protocol version mismatch: expected {expected}, got {got}")
            }
            FramingError::Io(e) => write!(f, "IO error: {e}"),
        }
    }
}

impl std::error::Error for FramingError {}

// ---------------------------------------------------------------------------
// Tokio TCP helpers (behind `tcp` feature)
// ---------------------------------------------------------------------------

/// Read exactly `n` bytes from an async reader.
#[cfg(feature = "tcp")]
pub async fn read_exact<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut R,
    buf: &mut [u8],
) -> Result<(), FramingError> {
    tokio::io::AsyncReadExt::read_exact(reader, buf)
        .await
        .map(|_| ())
        .map_err(|e| FramingError::Io(e.to_string()))
}

/// Write all bytes to an async writer.
#[cfg(feature = "tcp")]
pub async fn write_all<W: tokio::io::AsyncWrite + Unpin>(
    writer: &mut W,
    buf: &[u8],
) -> Result<(), FramingError> {
    tokio::io::AsyncWriteExt::write_all(writer, buf)
        .await
        .map_err(|e| FramingError::Io(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_encode_roundtrip() {
        let hello = HelloMessage {
            protocol_version: 0,
            endpoint_url: "opc.tcp://localhost:4840".to_string(),
            receive_buffer_size: 65536,
            send_buffer_size: 65536,
            max_message_size: 1048576,
            max_chunk_count: 32,
        };
        let encoded = hello.encode();
        // Decode: skip the 8-byte header (msg_type + chunk_type + message_size).
        let decoded = HelloMessage::decode(&encoded[9..]).unwrap();
        assert_eq!(decoded.protocol_version, 0);
        assert_eq!(decoded.endpoint_url, "opc.tcp://localhost:4840");
        assert_eq!(decoded.receive_buffer_size, 65536);
    }

    #[test]
    fn acknowledge_encode_roundtrip() {
        let ack = AcknowledgeMessage {
            protocol_version: 0,
            receive_buffer_size: 65536,
            send_buffer_size: 65536,
            max_message_size: 1048576,
            max_chunk_count: 32,
        };
        let encoded = ack.encode();
        assert_eq!(&encoded[0..4], &MSG_TYPE_ACK);
        assert_eq!(encoded.len(), 29);
    }

    #[test]
    fn chunk_header_parse_msg() {
        // Build a minimal MSG chunk header.
        let mut data = Vec::new();
        data.extend_from_slice(&MSG_TYPE_MSG);
        data.push(b'C');
        data.extend_from_slice(&21u32.to_le_bytes()); // message_size
        data.extend_from_slice(&42u32.to_le_bytes()); // secure_channel_id
        data.extend_from_slice(&1u32.to_le_bytes());  // sequence_number
        data.extend_from_slice(&100u32.to_le_bytes()); // request_id

        let (header, end) = ChunkHeader::parse(&data).unwrap();
        assert_eq!(header.message_type, MSG_TYPE_MSG);
        assert_eq!(header.secure_channel_id, 42);
        assert_eq!(header.sequence_number, 1);
        assert_eq!(header.request_id, 100);
        assert_eq!(end, 21);
    }

    #[test]
    fn error_encode() {
        let err = ErrorMessage {
            error_code: 0x80010000,
            reason: "BadTcpMessageTooLarge".to_string(),
        };
        let encoded = err.encode();
        assert_eq!(&encoded[0..4], &MSG_TYPE_ERR);
    }
}
