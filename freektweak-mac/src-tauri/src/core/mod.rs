pub mod admin;
pub mod autorun;
pub mod events;
pub mod geoip;
pub mod hosts;
pub mod icons;
pub mod netmon;
pub mod pfctl;
pub mod privacy;
pub mod rdns;
pub mod settings;
pub mod stats;
pub mod updater;
pub mod watch;

use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("{0}")]
    Msg(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

impl Serialize for CoreError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}
