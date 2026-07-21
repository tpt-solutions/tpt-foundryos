//! OPC-UA TCP server: listens for connections, performs the Hello/Acknowledge
//! handshake, and serves read/write requests from the address space.
//!
//! Behind the `tcp` feature flag — requires `tokio`.

use std::sync::Arc;

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::RwLock;

use super::framing::{
    AcknowledgeMessage, FramingError, HelloMessage, PROTOCOL_VERSION,
};
use crate::AddressSpace;

/// Configuration for the OPC-UA TCP server.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// TCP address to bind (e.g. "0.0.0.0:4840").
    pub bind_addr: String,
    /// Receive buffer size advertised in the Acknowledge message.
    pub receive_buffer_size: u32,
    /// Send buffer size advertised in the Acknowledge message.
    pub send_buffer_size: u32,
    /// Maximum message size.
    pub max_message_size: u32,
    /// Maximum chunk count.
    pub max_chunk_count: u32,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_addr: "0.0.0.0:4840".to_string(),
            receive_buffer_size: 65536,
            send_buffer_size: 65536,
            max_message_size: 1048576,
            max_chunk_count: 32,
        }
    }
}

/// An OPC-UA TCP server. Holds the shared address space and listens for
/// client connections.
pub struct OpcuaTcpServer {
    config: ServerConfig,
    address_space: Arc<RwLock<AddressSpace>>,
}

impl OpcuaTcpServer {
    /// Create a new server with the given config and an empty address space.
    pub fn new(config: ServerConfig) -> Self {
        Self {
            config,
            address_space: Arc::new(RwLock::new(AddressSpace::default())),
        }
    }

    /// Create a new server with a pre-populated address space.
    pub fn with_address_space(config: ServerConfig, address_space: AddressSpace) -> Self {
        Self {
            config,
            address_space: Arc::new(RwLock::new(address_space)),
        }
    }

    /// Borrow the address space (for populating nodes before starting).
    pub fn address_space(&self) -> &Arc<RwLock<AddressSpace>> {
        &self.address_space
    }

    /// Start the server. This blocks until the server is shut down or an
    /// error occurs. Each incoming connection is handled on a spawned task.
    pub async fn run(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let listener = TcpListener::bind(&self.config.bind_addr).await?;
        tracing::info!(addr = %self.config.bind_addr, "OPC-UA server listening");

        loop {
            let (stream, peer) = listener.accept().await?;
            tracing::debug!(peer = %peer, "accepted connection");

            let addr_space = Arc::clone(&self.address_space);
            let config = self.config.clone();

            tokio::spawn(async move {
                if let Err(e) = handle_connection(stream, addr_space, config).await {
                    tracing::warn!(peer = %peer, error = %e, "connection error");
                }
                tracing::debug!(peer = %peer, "connection closed");
            });
        }
    }

    /// Run the server for a limited time or until a shutdown signal.
    /// Returns after `max_connections` have been handled.
    pub async fn run_limited(
        &self,
        max_connections: usize,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let listener = TcpListener::bind(&self.config.bind_addr).await?;
        tracing::info!(addr = %self.config.bind_addr, "OPC-UA server listening (limited)");

        for _ in 0..max_connections {
            let (stream, peer) = listener.accept().await?;
            tracing::debug!(peer = %peer, "accepted connection");

            let addr_space = Arc::clone(&self.address_space);
            let config = self.config.clone();

            tokio::spawn(async move {
                if let Err(e) = handle_connection(stream, addr_space, config).await {
                    tracing::warn!(peer = %peer, error = %e, "connection error");
                }
            });
        }

        Ok(())
    }
}

/// Handle a single OPC-UA client connection: perform the Hello/Acknowledge
/// handshake, then process read/write requests in a loop.
async fn handle_connection(
    mut stream: TcpStream,
    address_space: Arc<RwLock<AddressSpace>>,
    config: ServerConfig,
) -> Result<(), FramingError> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    // --- Step 1: Read the Hello message header (9 bytes) ---
    let mut header_buf = [0u8; 9];
    stream.read_exact(&mut header_buf).await?;

    let msg_type = [header_buf[0], header_buf[1], header_buf[2], header_buf[3]];
    let _chunk_type = header_buf[4];
    let message_size = u32::from_le_bytes([header_buf[5], header_buf[6], header_buf[7], header_buf[8]]);

    if msg_type != super::framing::MSG_TYPE_HELO {
        return Err(FramingError::UnknownMessageType(msg_type));
    }

    // Read the Hello payload.
    let payload_size = (message_size as usize).saturating_sub(9);
    let mut payload = vec![0u8; payload_size];
    stream.read_exact(&mut payload).await?;

    let hello = HelloMessage::decode(&payload)?;

    if hello.protocol_version != PROTOCOL_VERSION {
        let err_msg = super::framing::ErrorMessage {
            error_code: 0x80010000,
            reason: format!(
                "Protocol version {} not supported, expected {}",
                hello.protocol_version, PROTOCOL_VERSION
            ),
        };
        stream.write_all(&err_msg.encode()).await?;
        return Ok(());
    }

    tracing::debug!(
        endpoint = %hello.endpoint_url,
        client_buffer = hello.receive_buffer_size,
        "hello received"
    );

    // --- Step 2: Send Acknowledge ---
    let ack = AcknowledgeMessage {
        protocol_version: PROTOCOL_VERSION,
        receive_buffer_size: config.receive_buffer_size,
        send_buffer_size: config.send_buffer_size,
        max_message_size: config.max_message_size,
        max_chunk_count: config.max_chunk_count,
    };
    stream.write_all(&ack.encode()).await?;

    // --- Step 3: Process messages in a loop ---
    loop {
        // Read next message header.
        let mut hdr_buf = [0u8; 9];
        match stream.read_exact(&mut hdr_buf).await {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(FramingError::Io(e.to_string())),
        }

        let msg_type = [hdr_buf[0], hdr_buf[1], hdr_buf[2], hdr_buf[3]];
        let message_size = u32::from_le_bytes([hdr_buf[5], hdr_buf[6], hdr_buf[7], hdr_buf[8]]);
        let payload_size = (message_size as usize).saturating_sub(9);
        let mut msg_payload = vec![0u8; payload_size];
        stream.read_exact(&mut msg_payload).await?;

        match msg_type {
            t if t == super::framing::MSG_TYPE_MSG => {
                // Parse the SecureConversationMessageSecurityHeader.
                if msg_payload.len() < 12 {
                    continue;
                }
                let _secure_channel_id =
                    u32::from_le_bytes([msg_payload[0], msg_payload[1], msg_payload[2], msg_payload[3]]);
                let _sequence_number =
                    u32::from_le_bytes([msg_payload[4], msg_payload[5], msg_payload[6], msg_payload[7]]);
                let request_id =
                    u32::from_le_bytes([msg_payload[8], msg_payload[9], msg_payload[10], msg_payload[11]]);

                // The body starts at offset 12. For now, treat the body as a
                // simple read/write request encoded as a string:
                //   "READ:<node_id>"   → respond with the node's value
                //   "WRITE:<node_id>:<hex_bytes>" → write the value
                let body = &msg_payload[12..];

                if let Ok(body_str) = std::str::from_utf8(body) {
                    let response_body = if let Some(node_id_str) = body_str.strip_prefix("READ:") {
                        if let Ok(node_id) = node_id_str.parse::<u32>() {
                            let space = address_space.read().await;
                            if let Some(value) = space.read(node_id) {
                                value.to_vec()
                            } else {
                                b"NOT_FOUND".to_vec()
                            }
                        } else {
                            b"BAD_NODE_ID".to_vec()
                        }
                    } else if let Some(write_payload) = body_str.strip_prefix("WRITE:") {
                        let parts: Vec<&str> = write_payload.splitn(2, ':').collect();
                        if parts.len() == 2 {
                            if let Ok(node_id) = parts[0].parse::<u32>() {
                                let value: Vec<u8> = parts[1]
                                    .bytes()
                                    .collect();
                                let mut space = address_space.write().await;
                                space.put(node_id, value);
                                b"OK".to_vec()
                            } else {
                                b"BAD_NODE_ID".to_vec()
                            }
                        } else {
                            b"BAD_WRITE".to_vec()
                        }
                    } else {
                        b"UNKNOWN_REQUEST".to_vec()
                    };

                    // Build a MSG response chunk.
                    let scid = 1u32; // placeholder secure channel id
                    let seq = 1u32; // placeholder sequence number
                    let resp_body_len = response_body.len();
                    let resp_size = 9 + 12 + resp_body_len;
                    let mut resp = Vec::with_capacity(resp_size);
                    resp.extend_from_slice(&super::framing::MSG_TYPE_MSG);
                    resp.push(b'C');
                    resp.extend_from_slice(&(resp_size as u32).to_le_bytes());
                    resp.extend_from_slice(&scid.to_le_bytes());
                    resp.extend_from_slice(&seq.to_le_bytes());
                    resp.extend_from_slice(&request_id.to_le_bytes());
                    resp.extend_from_slice(&response_body);

                    stream.write_all(&resp).await?;
                }
            }
            t if t == super::framing::MSG_TYPE_HELO => {
                // Re-handshake: send a new Acknowledge.
                let ack2 = AcknowledgeMessage {
                    protocol_version: PROTOCOL_VERSION,
                    receive_buffer_size: config.receive_buffer_size,
                    send_buffer_size: config.send_buffer_size,
                    max_message_size: config.max_message_size,
                    max_chunk_count: config.max_chunk_count,
                };
                stream.write_all(&ack2.encode()).await?;
            }
            t if t == super::framing::MSG_TYPE_ERR => {
                // Client sent an error; close the connection.
                break;
            }
            _ => {
                // Unknown message type: send an error and close.
                let err = super::framing::ErrorMessage {
                    error_code: 0x80010000,
                    reason: "Unsupported message type".to_string(),
                };
                stream.write_all(&err.encode()).await?;
                break;
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn server_accepts_hello_and_acknowledges() {
        let config = ServerConfig {
            bind_addr: "127.0.0.1:0".to_string(),
            ..Default::default()
        };
        let server = OpcuaTcpServer::new(config);

        // Get the bound address by starting the server in a limited mode.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        // Spawn the server to handle one connection.
        let addr_space = Arc::clone(&server.address_space);
        let cfg = server.config.clone();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let _ = handle_connection(stream, addr_space, cfg).await;
        });

        // Connect and send a Hello.
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let hello = HelloMessage {
            protocol_version: 0,
            endpoint_url: "opc.tcp://test:4840".to_string(),
            receive_buffer_size: 65536,
            send_buffer_size: 65536,
            max_message_size: 1048576,
            max_chunk_count: 32,
        };
        let hello_bytes = hello.encode();
        tokio::io::AsyncWriteExt::write_all(&mut stream, &hello_bytes)
            .await
            .unwrap();

        // Read the Acknowledge response.
        let mut ack_buf = [0u8; 29];
        tokio::io::AsyncReadExt::read_exact(&mut stream, &mut ack_buf)
            .await
            .unwrap();

        assert_eq!(&ack_buf[0..4], &super::super::framing::MSG_TYPE_ACK);
        let ack_size = u32::from_le_bytes([ack_buf[5], ack_buf[6], ack_buf[7], ack_buf[8]]);
        assert_eq!(ack_size, 29);
    }

    #[tokio::test]
    async fn server_rejects_wrong_protocol_version() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let addr_space = Arc::new(RwLock::new(AddressSpace::default()));
        let cfg = ServerConfig::default();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let _ = handle_connection(stream, addr_space, cfg).await;
        });

        let mut stream = TcpStream::connect(addr).await.unwrap();
        let hello = HelloMessage {
            protocol_version: 999, // Wrong version
            endpoint_url: "opc.tcp://test:4840".to_string(),
            receive_buffer_size: 65536,
            send_buffer_size: 65536,
            max_message_size: 1048576,
            max_chunk_count: 32,
        };
        tokio::io::AsyncWriteExt::write_all(&mut stream, &hello.encode())
            .await
            .unwrap();

        // Should receive an Error message.
        let mut err_buf = [0u8; 32];
        let n = tokio::io::AsyncReadExt::read(&mut stream, &mut err_buf)
            .await
            .unwrap();
        assert!(n >= 9);
        assert_eq!(&err_buf[0..4], &super::super::framing::MSG_TYPE_ERR);
    }
}
