use crate::node::Heard;
use anyhow::{Context, Result, bail, ensure};
use data_encoding::HEXLOWER;
use futures::{SinkExt, StreamExt};
use http::{HeaderValue, Uri, header::AUTHORIZATION};
use iroh::{EndpointId, RelayUrl, SecretKey};
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    sync::mpsc,
    time::{MissedTickBehavior, interval, sleep, timeout},
};
use tokio_websockets::{ClientBuilder, Limits, Message};

const HOME: &str = "https://tincan.spreadsheets600.workers.dev";
const PATIENCE: Duration = Duration::from_secs(20);
const PING: Duration = Duration::from_secs(25);
const SILENCE: Duration = Duration::from_secs(60);
const SOON: Duration = Duration::from_secs(2);
const LATE: Duration = Duration::from_secs(120);

#[derive(Debug, Serialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Ask {
    Claim { name: String },
    Knock { to: Whom },
    Answer { to: EndpointId, relay: RelayUrl },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Whom {
    Key(EndpointId),
    Name(String),
}

impl fmt::Display for Whom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Key(key) => write!(f, "{}", key.fmt_short()),
            Self::Name(name) => write!(f, "@{name}"),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Note {
    In {
        name: Option<String>,
    },
    Claimed {
        name: String,
    },
    Taken {
        name: String,
    },
    Knocked {
        to: Whom,
    },
    Nobody {
        to: Whom,
    },
    Knock {
        key: EndpointId,
        name: Option<String>,
    },
    Answered {
        key: EndpointId,
        name: Option<String>,
        relay: RelayUrl,
    },
    Slower,
    Now {
        at: u64,
    },
    #[serde(skip)]
    Shut,
}

pub fn is_username(name: &str) -> bool {
    (3..=20).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

pub async fn stay(key: SecretKey, mut asks: mpsc::UnboundedReceiver<Ask>, heard: mpsc::Sender<Heard>) {
    let mut skew = 0;
    let mut wait = SOON;
    loop {
        let began = Instant::now();
        if let Err(error) = visit(&key, &mut skew, &mut asks, &heard).await {
            log::info!("the server is not reached: {error:#}");
        }
        if heard.send(Heard::Desk(Note::Shut)).await.is_err() || asks.is_closed() {
            return;
        }
        if began.elapsed() > SILENCE {
            wait = SOON;
        }
        sleep(wait).await;
        wait = (wait * 2).min(LATE);
    }
}

async fn visit(
    key: &SecretKey,
    skew: &mut i64,
    asks: &mut mpsc::UnboundedReceiver<Ask>,
    heard: &mpsc::Sender<Heard>,
) -> Result<()> {
    let home = std::env::var("TINCAN_SERVER").unwrap_or(HOME.into());
    let uri: Uri = format!("{}/desk", home.replacen("http", "ws", 1)).parse()?;
    let host = uri.authority().context("the server has no address")?.as_str();
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as i64;
    let me = key.public();
    let at = now + *skew;
    let signature = key.sign(format!("tincan-desk/1 {host} {me} {at}").as_bytes());
    let mut proof = HeaderValue::from_str(&format!("Tincan {me} {at} {}", HEXLOWER.encode(&signature.to_bytes())))?;
    proof.set_sensitive(true);
    let door = ClientBuilder::from_uri(uri)
        .limits(Limits::default().max_payload_len(Some(16 * 1024)))
        .add_header(AUTHORIZATION, proof)?;
    let (mut socket, _) = timeout(PATIENCE, door.connect()).await.context("no answer")??;

    let mut ping = interval(PING);
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut last = Instant::now();
    loop {
        tokio::select! {
            ask = asks.recv() => {
                let Some(ask) = ask else { return Ok(socket.close().await?) };
                socket.send(Message::text(serde_json::to_string(&ask)?)).await?;
            }
            _ = ping.tick() => {
                ensure!(last.elapsed() < SILENCE, "it went silent");
                socket.send(Message::text("ping")).await?;
            }
            message = socket.next() => {
                let message = message.context("it closed the connection")??;
                last = Instant::now();
                let Some(text) = message.as_text().filter(|text| *text != "pong") else { continue };
                match serde_json::from_str(text)? {
                    Note::Now { at } => {
                        *skew = at as i64 - now;
                        bail!("this clock is off");
                    }
                    note => heard.send(Heard::Desk(note)).await.ok().context("nobody listens")?,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_read_and_asks_are_written() {
        let key = SecretKey::from_bytes(&[7; 32]).public();
        let note = serde_json::from_str(&format!(r#"{{"t":"knock","key":"{key}","name":null}}"#)).unwrap();
        assert!(matches!(note, Note::Knock { key: from, name: None } if from == key));
        let note = serde_json::from_str(r#"{"t":"nobody","to":"asha"}"#).unwrap();
        assert!(matches!(note, Note::Nobody { to: Whom::Name(name) } if name == "asha"));
        let ask = Ask::Knock { to: Whom::Key(key) };
        assert_eq!(serde_json::to_string(&ask).unwrap(), format!(r#"{{"t":"knock","to":"{key}"}}"#));
        assert!(is_username("asha_7") && !is_username("Asha") && !is_username("7asha") && !is_username("as"));
    }
}
