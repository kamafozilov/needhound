//! The private door between an agent and NeedHound: `needhound mcp` on one side, the background app on the other.

use std::{
    io::{self, Read, Write},
    os::unix::net::UnixStream,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

mod bridge;
mod client;
mod door;
mod peer;

pub use bridge::run;
#[cfg(test)]
pub use client::Link;
pub use door::{Desk, Door, bind};
pub use peer::connected;

pub const GREETING: &[u8; 4] = b"NHA1";
const MAX_FRAME: usize = 65536;

/// The name and version that a program gives itself. It is not proof of anything.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Caller {
    pub name: String,
    pub version: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Ask {
    Read,
    Submit { review_id: String, result: Value },
}

#[derive(Debug, PartialEq)]
pub struct Answer {
    pub ok: bool,
    pub text: String,
}

impl Answer {
    pub fn yes(text: impl Into<String>) -> Self {
        Self {
            ok: true,
            text: text.into(),
        }
    }

    pub fn no(text: impl Into<String>) -> Self {
        Self {
            ok: false,
            text: text.into(),
        }
    }
}

fn plain(text: &str) -> String {
    let mut plain = String::new();
    for c in text.trim().chars() {
        if c.is_ascii_graphic() || c == ' ' {
            plain.push(c);
        } else {
            plain.extend(c.escape_default());
        }
        if plain.len() >= 64 {
            plain.truncate(64);
            break;
        }
    }
    plain
}

impl Caller {
    /// Hidden and look-alike characters become visible, so a name on the screen is the name that was sent.
    fn shown(&self) -> Self {
        let name = plain(&self.name);
        Self {
            name: if name.is_empty() {
                "unnamed program".into()
            } else {
                name
            },
            version: self
                .version
                .as_deref()
                .map(plain)
                .filter(|version| !version.is_empty()),
        }
    }
}

fn write_frame(mut socket: &UnixStream, parts: [&[u8]; 2]) -> io::Result<()> {
    let length = parts[0].len() + parts[1].len();
    if length > MAX_FRAME {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut frame = Vec::with_capacity(length + 4);
    frame.extend((length as u32).to_be_bytes());
    frame.extend(parts[0]);
    frame.extend(parts[1]);
    socket.write_all(&frame)
}

fn read_frame(mut socket: &UnixStream) -> io::Result<Vec<u8>> {
    let mut length = [0; 4];
    socket.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length) as usize;
    if length > MAX_FRAME {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut frame = vec![0; length];
    socket.read_exact(&mut frame)?;
    Ok(frame)
}

#[test]
fn a_name_cannot_hide_characters_or_look_like_another_name() {
    let shown = |name: &str| {
        let caller = Caller {
            name: name.into(),
            version: Some(name.into()),
        };
        caller.shown().name
    };
    assert_eq!(shown("claude-code"), "claude-code");
    assert_eq!(shown("claude-code\u{200b}"), "claude-code\\u{200b}");
    assert_eq!(shown("\u{441}laude-code"), "\\u{441}laude-code");
    assert_eq!(shown("a\nb\u{202e}"), "a\\nb\\u{202e}");
    assert_eq!(shown("  "), "unnamed program");
    assert_eq!(shown(&"x".repeat(500)).len(), 64);
}
