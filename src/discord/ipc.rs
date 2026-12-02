use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::discord::discovery;

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;
const MAX_FRAME: u32 = 1024 * 1024;
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);

pub trait IpcStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> IpcStream for T {}

pub fn encode(op: u32, payload: &Value) -> Vec<u8> {
    let body = payload.to_string().into_bytes();
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend_from_slice(&op.to_le_bytes());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(&body);
    frame
}

pub async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> Result<(u32, Value)> {
    let mut header = [0u8; 8];
    reader.read_exact(&mut header).await?;
    let op = u32::from_le_bytes(header[..4].try_into()?);
    let len = u32::from_le_bytes(header[4..].try_into()?);
    if len > MAX_FRAME {
        bail!("frame too large");
    }
    let mut body = vec![0u8; len as usize];
    reader.read_exact(&mut body).await?;
    Ok((op, serde_json::from_slice(&body)?))
}

pub async fn write_frame<W: AsyncWrite + Unpin>(writer: &mut W, op: u32, payload: &Value) -> Result<()> {
    writer.write_all(&encode(op, payload)).await?;
    writer.flush().await?;
    Ok(())
}

pub struct Client {
    stream: Box<dyn IpcStream>,
    nonce: u64,
}

impl Client {
    pub async fn connect(client_id: &str) -> Result<Self> {
        let stream = open_stream().await?;
        Self::handshake(stream, client_id).await
    }

    pub async fn handshake(mut stream: Box<dyn IpcStream>, client_id: &str) -> Result<Self> {
        write_frame(
            &mut stream,
            OP_HANDSHAKE,
            &json!({ "v": 1, "client_id": client_id }),
        )
        .await?;
        let (op, payload) = tokio::time::timeout(RESPONSE_TIMEOUT, read_frame(&mut stream))
            .await
            .context("Discord did not answer the handshake")??;
        match op {
            OP_FRAME if payload["evt"] == "READY" => Ok(Self { stream, nonce: 0 }),
            OP_CLOSE => bail!(
                "Discord closed the connection: {}",
                payload["message"].as_str().unwrap_or("unknown reason")
            ),
            _ => bail!("unexpected handshake reply"),
        }
    }

    pub async fn set_activity(&mut self, activity: Option<&Value>) -> Result<()> {
        self.nonce += 1;
        let nonce = format!("disclaude-{}", self.nonce);
        let frame = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": activity },
            "nonce": nonce,
        });
        write_frame(&mut self.stream, OP_FRAME, &frame).await?;
        tokio::time::timeout(RESPONSE_TIMEOUT, self.await_reply(&nonce))
            .await
            .context("Discord did not answer")?
    }

    async fn await_reply(&mut self, nonce: &str) -> Result<()> {
        loop {
            let (op, payload) = read_frame(&mut self.stream).await?;
            match op {
                OP_PING => write_frame(&mut self.stream, OP_PONG, &payload).await?,
                OP_CLOSE => bail!("Discord closed the connection"),
                OP_FRAME if payload["nonce"] == nonce => {
                    if payload["evt"] == "ERROR" {
                        bail!(
                            "Discord rejected the activity: {}",
                            payload["data"]["message"].as_str().unwrap_or("unknown error")
                        );
                    }
                    return Ok(());
                }
                _ => {}
            }
        }
    }
}

#[cfg(unix)]
async fn open_stream() -> Result<Box<dyn IpcStream>> {
    for path in discovery::usable_unix_sockets(discovery::process_env) {
        if let Ok(stream) = tokio::net::UnixStream::connect(&path).await {
            return Ok(Box::new(stream));
        }
    }
    bail!("no Discord IPC socket found")
}

#[cfg(windows)]
async fn open_stream() -> Result<Box<dyn IpcStream>> {
    use tokio::net::windows::named_pipe::ClientOptions;
    for name in discovery::windows_pipe_candidates(discovery::process_env) {
        if let Ok(pipe) = ClientOptions::new().open(&name) {
            return Ok(Box::new(pipe));
        }
    }
    bail!("no Discord IPC pipe found")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn frames_round_trip() {
        let (mut a, mut b) = tokio::io::duplex(1024);
        write_frame(&mut a, OP_FRAME, &json!({"x": 1})).await.unwrap();
        let (op, payload) = read_frame(&mut b).await.unwrap();
        assert_eq!((op, payload), (OP_FRAME, json!({"x": 1})));
    }

    #[tokio::test]
    async fn handshake_and_set_activity_against_fake_discord() {
        let (client_side, mut server) = tokio::io::duplex(64 * 1024);
        let fake = tokio::spawn(async move {
            let (op, hello) = read_frame(&mut server).await.unwrap();
            assert_eq!(op, OP_HANDSHAKE);
            assert_eq!(hello["client_id"], "42");
            write_frame(&mut server, OP_FRAME, &json!({"cmd": "DISPATCH", "evt": "READY"}))
                .await
                .unwrap();
            let (_, set) = read_frame(&mut server).await.unwrap();
            write_frame(&mut server, OP_PING, &json!({})).await.unwrap();
            let (pong, _) = read_frame(&mut server).await.unwrap();
            assert_eq!(pong, OP_PONG);
            write_frame(
                &mut server,
                OP_FRAME,
                &json!({"cmd": "SET_ACTIVITY", "nonce": set["nonce"]}),
            )
            .await
            .unwrap();
            let (_, rejected) = read_frame(&mut server).await.unwrap();
            write_frame(
                &mut server,
                OP_FRAME,
                &json!({"evt": "ERROR", "nonce": rejected["nonce"], "data": {"message": "bad"}}),
            )
            .await
            .unwrap();
            set
        });
        let mut client = Client::handshake(Box::new(client_side), "42").await.unwrap();
        client
            .set_activity(Some(&json!({"details": "Coding"})))
            .await
            .unwrap();
        assert!(client.set_activity(None).await.is_err());
        let set = fake.await.unwrap();
        assert_eq!(set["cmd"], "SET_ACTIVITY");
        assert_eq!(set["args"]["activity"]["details"], "Coding");
    }

    #[tokio::test]
    async fn handshake_close_is_reported() {
        let (client_side, mut server) = tokio::io::duplex(1024);
        tokio::spawn(async move {
            let _ = read_frame(&mut server).await;
            write_frame(
                &mut server,
                OP_CLOSE,
                &json!({"code": 4000, "message": "Invalid Client ID"}),
            )
            .await
            .unwrap();
        });
        let err = Client::handshake(Box::new(client_side), "1").await.err().unwrap();
        assert!(err.to_string().contains("Invalid Client ID"));
    }
}
