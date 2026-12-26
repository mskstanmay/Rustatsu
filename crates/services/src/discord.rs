//! "Reading ..." status in Discord, through the socket the Discord desktop app offers to other
//! programs.
//!
//! Deviation: Kotatsu logs in to Discord as the user with their account token. Discord forbids
//! that and suspends accounts for it, so only the official way is used here. It needs an
//! application ID from Discord's developer page.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{Error, Result};

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
/// Discord never sends large answers; more than this is not Discord.
const MAX_FRAME: u32 = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);

trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

pub struct Discord {
    stream: Box<dyn Stream>,
    nonce: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Activity {
    /// First line, the title.
    pub details: String,
    /// Second line, the chapter.
    pub state: String,
    /// Start of reading, in seconds since 1970.
    pub started_at: i64,
}

impl Discord {
    /// Connects to the Discord app on this computer.
    pub async fn connect(application_id: &str) -> Result<Self> {
        for i in 0..10 {
            if let Ok(stream) = open(i).await {
                return Self::handshake(stream, application_id).await;
            }
        }
        Err(Error::Service("Discord is not running".into()))
    }

    async fn handshake(stream: Box<dyn Stream>, application_id: &str) -> Result<Self> {
        let mut discord = Self { stream, nonce: 0 };
        let hello = json!({ "v": 1, "client_id": application_id });
        discord.request(HANDSHAKE, &hello).await?;
        Ok(discord)
    }

    /// Shows an activity, or clears it with `None`.
    pub async fn set_activity(&mut self, activity: Option<&Activity>) -> Result<()> {
        self.nonce += 1;
        let activity = activity.map(|a| {
            json!({
                "type": 3, // Watching: there is no "reading".
                "details": limit(&a.details),
                "state": limit(&a.state),
                "timestamps": { "start": a.started_at },
            })
        });
        let command = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": activity },
            "nonce": self.nonce.to_string(),
        });
        let answer = self.request(FRAME, &command).await?;
        if answer["evt"] == "ERROR" {
            let message = answer["data"]["message"].as_str().unwrap_or("unknown error");
            return Err(Error::Service(format!("Discord answered: {message}")));
        }
        Ok(())
    }

    async fn request(&mut self, opcode: u32, payload: &Value) -> Result<Value> {
        let exchange = async {
            let body = payload.to_string().into_bytes();
            let mut frame = opcode.to_le_bytes().to_vec();
            frame.extend((body.len() as u32).to_le_bytes());
            frame.extend(body);
            self.stream.write_all(&frame).await?;
            self.stream.flush().await?;
            let opcode = self.stream.read_u32_le().await?;
            let length = self.stream.read_u32_le().await?;
            if length > MAX_FRAME {
                return Err(Error::Answer("oversized message".into()));
            }
            let mut body = vec![0; length as usize];
            self.stream.read_exact(&mut body).await?;
            let value: Value = serde_json::from_slice(&body).map_err(|e| Error::Answer(e.to_string()))?;
            if opcode == CLOSE {
                let message = value["message"].as_str().unwrap_or("connection closed");
                return Err(Error::Service(format!("Discord answered: {message}")));
            }
            Ok(value)
        };
        tokio::time::timeout(TIMEOUT, exchange)
            .await
            .unwrap_or_else(|_| Err(Error::Service("Discord did not answer".into())))
    }
}

/// Discord takes 2 to 128 characters.
fn limit(text: &str) -> String {
    let mut text: String = text.chars().take(128).collect();
    while text.chars().count() < 2 {
        text.push(' ');
    }
    text
}

#[cfg(windows)]
async fn open(i: u8) -> Result<Box<dyn Stream>> {
    let path = format!(r"\\.\pipe\discord-ipc-{i}");
    Ok(Box::new(
        tokio::net::windows::named_pipe::ClientOptions::new().open(path)?,
    ))
}

#[cfg(unix)]
async fn open(i: u8) -> Result<Box<dyn Stream>> {
    let dir = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .find_map(std::env::var_os)
        .unwrap_or_else(|| "/tmp".into());
    // On Linux, Discord from Flatpak or Snap has its socket in a folder of its own.
    let mut last = None;
    for place in ["", "app/com.discordapp.Discord", "snap.discord"] {
        let path = std::path::Path::new(&dir)
            .join(place)
            .join(format!("discord-ipc-{i}"));
        match tokio::net::UnixStream::connect(path).await {
            Ok(stream) => return Ok(Box::new(stream)),
            Err(e) => last = Some(e),
        }
    }
    Err(last.expect("three places were tried").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn answer(stream: &mut tokio::io::DuplexStream, opcode: u32, body: &str) -> (u32, Value) {
        let sent = stream.read_u32_le().await.unwrap();
        let mut data = vec![0; stream.read_u32_le().await.unwrap() as usize];
        stream.read_exact(&mut data).await.unwrap();
        stream.write_u32_le(opcode).await.unwrap();
        stream.write_u32_le(body.len() as u32).await.unwrap();
        stream.write_all(body.as_bytes()).await.unwrap();
        (sent, serde_json::from_slice(&data).unwrap())
    }

    #[tokio::test]
    async fn speaks_the_protocol() {
        let (client, mut server) = tokio::io::duplex(4096);
        let app = tokio::spawn(async move {
            let mut discord = Discord::handshake(Box::new(client), "123").await?;
            let activity = Activity {
                details: "Berserk".into(),
                state: "x".repeat(300),
                started_at: 5,
            };
            discord.set_activity(Some(&activity)).await?;
            discord.set_activity(None).await?;
            discord.set_activity(None).await
        });
        let hello = answer(&mut server, FRAME, r#"{"evt":"READY"}"#).await;
        assert_eq!(hello, (HANDSHAKE, json!({"v": 1, "client_id": "123"})));
        let (opcode, shown) = answer(&mut server, FRAME, r#"{"evt":null}"#).await;
        assert_eq!((opcode, &shown["cmd"]), (FRAME, &json!("SET_ACTIVITY")));
        assert_eq!(shown["args"]["activity"]["details"], "Berserk");
        assert_eq!(shown["args"]["activity"]["state"].as_str().unwrap().len(), 128);
        let (_, cleared) = answer(&mut server, FRAME, r#"{"evt":null}"#).await;
        assert_eq!(cleared["args"]["activity"], Value::Null);
        answer(&mut server, FRAME, r#"{"evt":"ERROR","data":{"message":"no"}}"#).await;
        assert_eq!(
            app.await.unwrap().unwrap_err().to_string(),
            "Discord answered: no"
        );
        assert_eq!(limit(""), "  ");
    }
}
