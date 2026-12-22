use std::{io, os::unix::net::UnixStream, path::Path, time::Duration};

use super::{Answer, Ask, Caller, GREETING, door, read_frame, write_frame};

/// NeedHound may hold a read while the person decides about the program that asks.
const PATIENCE: Duration = Duration::from_secs(45);

pub enum Missed {
    NotRunning,
    OtherVersion,
    Refused(String),
}

/// One connection. NeedHound knows a program by its connection, so a new one is a new program.
pub struct Link {
    socket: UnixStream,
    pub caller: Caller,
}

impl Link {
    pub fn open(directory: &Path, caller: Caller) -> Result<Self, Missed> {
        let link = Self {
            socket: door::connect(directory).map_err(|_| Missed::NotRunning)?,
            caller,
        };
        let greeting = link.greet().map_err(|_| Missed::NotRunning)?;
        if &greeting != GREETING {
            return Err(Missed::OtherVersion);
        }
        write_frame(
            &link.socket,
            [&serde_json::to_vec(&link.caller).unwrap(), b""],
        )
        .and_then(|()| link.hear())
        .map_err(|_| Missed::NotRunning)
        .and_then(|answer| match answer.ok {
            true => Ok(link),
            false => Err(Missed::Refused(answer.text)),
        })
    }

    /// The same connection, so that a test can close it while an answer is on its way.
    #[cfg(test)]
    pub fn twin(&self) -> UnixStream {
        self.socket.try_clone().unwrap()
    }

    fn greet(&self) -> io::Result<[u8; 4]> {
        self.socket.set_read_timeout(Some(PATIENCE))?;
        self.socket.set_write_timeout(Some(PATIENCE))?;
        let mut greeting = [0; 4];
        io::Read::read_exact(&mut &self.socket, &mut greeting)?;
        Ok(greeting)
    }

    fn hear(&self) -> io::Result<Answer> {
        let mut frame = read_frame(&self.socket)?;
        let ok = match frame.first() {
            Some(b'+') => true,
            Some(b'-') => false,
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        let text = String::from_utf8(frame.split_off(1)).map_err(io::Error::other)?;
        Ok(Answer { ok, text })
    }

    pub fn ask(&self, ask: &Ask) -> io::Result<Answer> {
        write_frame(&self.socket, [&serde_json::to_vec(ask)?, b""])?;
        self.hear()
    }
}
