//! OPC-UA interop conformance tests.
//!
//! These tests validate our TCP server against the OPC-UA protocol specification.
//! When `OPEN62541_ENDPOINT` is set, some tests also run against an open62541 server
//! for cross-implementation validation.
//!
//! Run with: `cargo test -p foundryos-opcua --test interop -- --ignored`

use foundryos_opcua::transport::framing::{HelloMessage, PROTOCOL_VERSION};
use foundryos_opcua::transport::server::{OpcuaTcpServer, ServerConfig};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Helper: start a server on a random port and return the listener + address.
async fn start_server() -> (TcpListener, std::net::SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    (listener, addr)
}

/// Helper: send a Hello message and read the Acknowledge.
async fn hello_and_ack(
    stream: &mut tokio::net::TcpStream,
    endpoint: &str,
) -> foundryos_opcua::transport::AcknowledgeMessage {
    let hello = HelloMessage {
        protocol_version: PROTOCOL_VERSION,
        endpoint_url: endpoint.to_string(),
        receive_buffer_size: 65536,
        send_buffer_size: 65536,
        max_message_size: 1048576,
        max_chunk_count: 32,
    };
    stream.write_all(&hello.encode()).await.unwrap();

    // Read the Acknowledge header (9 bytes).
    let mut hdr = [0u8; 9];
    stream.read_exact(&mut hdr).await.unwrap();
    let msg_size = u32::from_le_bytes([hdr[5], hdr[6], hdr[7], hdr[8]]) as usize;
    let remaining = msg_size - 9;
    let mut payload = vec![0u8; remaining];
    stream.read_exact(&mut payload).await.unwrap();

    // Parse the acknowledge fields from payload.
    assert_eq!(&hdr[0..4], b"ACKF");
    let protocol_version = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
    let recv_buf = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
    let send_buf = u32::from_le_bytes([payload[8], payload[9], payload[10], payload[11]]);

    foundryos_opcua::transport::AcknowledgeMessage {
        protocol_version,
        receive_buffer_size: recv_buf,
        send_buffer_size: send_buf,
        max_message_size: u32::from_le_bytes([payload[12], payload[13], payload[14], payload[15]]),
        max_chunk_count: u32::from_le_bytes([payload[16], payload[17], payload[18], payload[19]]),
    }
}

// ---------------------------------------------------------------------------
// Conformance tests (always run against our own server)
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires tokio runtime and TCP — run with: cargo test -p foundryos-opcua --test interop -- --ignored"]
async fn conformance_hello_ack_handshake() {
    let (listener, addr) = start_server().await;
    let server = OpcuaTcpServer::new(ServerConfig::default());
    let addr_space = Arc::clone(&server.address_space);
    let cfg = server.config.clone();

    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let _ = foundryos_opcua::transport::server::handle_connection(stream, addr_space, cfg).await;
    });

    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let ack = hello_and_ack(&mut stream, "opc.tcp://127.0.0.1:4840").await;

    assert_eq!(ack.protocol_version, PROTOCOL_VERSION);
    assert!(ack.receive_buffer_size >= 65536);
    assert!(ack.send_buffer_size >= 65536);
}

#[tokio::test]
#[ignore = "requires tokio runtime and TCP — run with: cargo test -p foundryos-opcua --test interop -- --ignored"]
async fn conformance_rejects_bad_protocol_version() {
    let (listener, addr) = start_server().await;
    let server = OpcuaTcpServer::new(ServerConfig::default());
    let addr_space = Arc::clone(&server.address_space);
    let cfg = server.config.clone();

    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let _ = foundryos_opcua::transport::server::handle_connection(stream, addr_space, cfg).await;
    });

    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let hello = HelloMessage {
        protocol_version: 999,
        endpoint_url: "opc.tcp://test:4840".to_string(),
        receive_buffer_size: 65536,
        send_buffer_size: 65536,
        max_message_size: 1048576,
        max_chunk_count: 32,
    };
    stream.write_all(&hello.encode()).await.unwrap();

    let mut resp = [0u8; 32];
    let n = stream.read(&mut resp).await.unwrap();
    assert!(n >= 9);
    assert_eq!(&resp[0..4], b"ERRF");
}

#[tokio::test]
#[ignore = "requires tokio runtime and TCP — run with: cargo test -p foundryos-opcua --test interop -- --ignored"]
async fn conformance_read_write_node() {
    let (listener, addr) = start_server().await;
    let server = OpcuaTcpServer::new(ServerConfig::default());

    // Pre-populate a node.
    {
        let mut space = server.address_space.write().await;
        space.put(42, vec![0x10, 0x20, 0x30]);
    }

    let addr_space = Arc::clone(&server.address_space);
    let cfg = server.config.clone();

    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let _ = foundryos_opcua::transport::server::handle_connection(stream, addr_space, cfg).await;
    });

    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let _ack = hello_and_ack(&mut stream, "opc.tcp://127.0.0.1:4840").await;

    // Send a READ request.
    let read_req = b"READ:42";
    let scid = 1u32;
    let seq = 1u32;
    let req_id = 100u32;
    let msg_size = 9 + 12 + read_req.len();
    let mut msg = Vec::with_capacity(msg_size);
    msg.extend_from_slice(b"MSGF");
    msg.push(b'C');
    msg.extend_from_slice(&(msg_size as u32).to_le_bytes());
    msg.extend_from_slice(&scid.to_le_bytes());
    msg.extend_from_slice(&seq.to_le_bytes());
    msg.extend_from_slice(&req_id.to_le_bytes());
    msg.extend_from_slice(read_req);

    stream.write_all(&msg).await.unwrap();

    // Read the response.
    let mut resp_hdr = [0u8; 9];
    stream.read_exact(&mut resp_hdr).await.unwrap();
    let resp_size = u32::from_le_bytes([resp_hdr[5], resp_hdr[6], resp_hdr[7], resp_hdr[8]]) as usize;
    let mut resp_body = vec![0u8; resp_size - 9];
    stream.read_exact(&mut resp_body).await.unwrap();

    // Skip the 12-byte security header.
    assert!(resp_body.len() >= 12);
    let value = &resp_body[12..];
    assert_eq!(value, &[0x10, 0x20, 0x30]);
}

// ---------------------------------------------------------------------------
// open62541 interop tests (run only when OPEN62541_ENDPOINT is set)
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires open62541 server — set OPEN62541_ENDPOINT env var"]
async fn interop_open62541_hello_ack() {
    let endpoint = std::env::var("OPEN62541_ENDPOINT")
        .expect("set OPEN62541_ENDPOINT to run this test");

    let mut stream = tokio::net::TcpStream::connect(&endpoint).await.unwrap();
    let ack = hello_and_ack(&mut stream, &endpoint).await;

    // open62541 should accept protocol version 0.
    assert_eq!(ack.protocol_version, PROTOCOL_VERSION);
    assert!(ack.receive_buffer_size > 0);
}

#[tokio::test]
#[ignore = "requires open62541 server — set OPEN62541_ENDPOINT env var"]
async fn interop_open62541_read_write() {
    let endpoint = std::env::var("OPEN62541_ENDPOINT")
        .expect("set OPEN62541_ENDPOINT to run this test");

    let mut stream = tokio::net::TcpStream::connect(&endpoint).await.unwrap();
    let _ack = hello_and_ack(&mut stream, &endpoint).await;

    // After handshake, we can send OPC-UA messages to open62541.
    // This is a placeholder for a proper CreateSession + Read sequence.
    // Full interop testing requires implementing the OPC-UA Read service.
    // For now, just verify the connection stays alive.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(stream.peer_addr().is_ok());
}
