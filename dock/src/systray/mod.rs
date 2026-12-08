//! Background apps' tray icons: Zebar's systray-util, vendored (MIT) and adapted to std-only dependencies (see the
//! file headers). It spies on the shell's tray messages with its own hidden Shell_TrayWnd and forwards them.
#![allow(dead_code)] // kept close to upstream: parts the dock doesn't call stay

/// systray-util's tracing calls, sent to the dock's optional log.
macro_rules! trace {
    ($($t:tt)*) => { crate::log(&format!($($t)*)) };
}

mod systray;
mod tray_spy;
mod util;

pub use systray::*;
pub(crate) use tray_spy::*;
pub(crate) use util::*;

/// An icon's pixels: straight RGBA, row by row.
#[derive(Clone, PartialEq, Eq)]
pub struct Icon {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug)]
pub enum Error {
    Windows(windows::core::Error),
    Cast(std::num::TryFromIntError),
    MessageWindowCreationFailed,
    ForwardMessageFailed(String),
    CopyDataInvalid,
    IconConversionFailed,
    IconNotFound,
    InoperableIcon,
    InvalidIconId,
    TrayNotFound,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{self:?}") }
}

impl From<windows::core::Error> for Error {
    fn from(e: windows::core::Error) -> Self { Error::Windows(e) }
}

impl From<std::num::TryFromIntError> for Error {
    fn from(e: std::num::TryFromIntError) -> Self { Error::Cast(e) }
}

pub type Result<T> = std::result::Result<T, Error>;
