//! One place in Windows that holds a setting, and the value it holds.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hive {
    Hklm,
    Hkcu,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Slot {
    /// A registry value. An empty name is the key's default value.
    Registry { hive: Hive, key: String, name: String },
    /// A service's start type, 0 to 4, plus [`DELAYED`].
    Service { name: String },
    /// A plugged-in power setting in one specific power plan.
    Power { scheme: String, subgroup: String, setting: String },
    /// Whether a scheduled task is enabled.
    Task { path: String },
    /// An override in one boot entry.
    Boot { entry: String, element: String },
    /// An app installed for the signed-in user. The value is its family name.
    App { name: String },
    /// A display's refresh rate, by Windows' name for the display.
    Refresh { display: String },
    /// A folder Defender's real-time scan leaves out.
    ScanSkip { path: String },
    /// Stratum's own scheduled task, which sets changes again after a Windows update.
    Keeper,
}

/// Registry data is kept as its raw type and bytes, so any type comes back exactly as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum Value {
    Absent,
    Raw {
        ty: u32,
        #[serde(serialize_with = "to_hex", deserialize_with = "from_hex")]
        bytes: Vec<u8>,
    },
    Number {
        n: u32,
    },
    Bool {
        on: bool,
    },
    Text {
        text: String,
    },
}

pub const REG_SZ: u32 = 1;
pub const REG_EXPAND_SZ: u32 = 2;
pub const REG_BINARY: u32 = 3;
pub const REG_DWORD: u32 = 4;
pub const REG_MULTI_SZ: u32 = 7;
pub const REG_QWORD: u32 = 11;

impl Value {
    pub fn dword(n: u32) -> Self {
        Self::Raw { ty: REG_DWORD, bytes: n.to_le_bytes().to_vec() }
    }

    pub fn string(s: &str) -> Self {
        Self::Raw { ty: REG_SZ, bytes: wide_bytes(s) }
    }

    pub fn number(n: u32) -> Self {
        Self::Number { n }
    }

    pub fn as_dword(&self) -> Option<u32> {
        match self {
            Self::Raw { ty: REG_DWORD, bytes } => Some(u32::from_le_bytes(bytes.as_slice().try_into().ok()?)),
            Self::Number { n } => Some(*n),
            _ => None,
        }
    }

    pub fn as_text(&self) -> Option<String> {
        match self {
            Self::Raw { ty: REG_SZ | REG_EXPAND_SZ, bytes } => {
                let units: Vec<u16> = bytes.as_chunks().0.iter().map(|p| u16::from_le_bytes(*p)).collect();
                Some(String::from_utf16_lossy(&units).trim_end_matches('\0').to_string())
            }
            Self::Text { text } => Some(text.clone()),
            _ => None,
        }
    }
}

/// UTF-16LE with a terminating null, the way Windows stores strings.
fn wide_bytes(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn to_hex<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&hex(bytes))
}

fn from_hex<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
    let text = String::deserialize(d)?;
    let bad = || serde::de::Error::custom("expected pairs of hex digits");
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return Err(bad());
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).map_err(|_| bad())).collect()
}

/// Added to a service's start type 2 when Windows waits a while before starting it.
pub const DELAYED: u32 = 0x100;

/// The name of the task behind [`Slot::Keeper`].
pub const KEEPER: &str = r"\Stratum\Keep my choices";

const START_TYPES: [&str; 5] = ["boot", "system", "automatic", "manual", "disabled"];

impl Slot {
    /// How to say `value` when it sits in this slot.
    pub fn describe(&self, value: &Value) -> String {
        match (self, value) {
            (Self::App { .. }, Value::Absent) => "not installed".into(),
            (Self::App { .. }, _) => "installed".into(),
            (Self::Boot { .. }, Value::Absent) => "Windows default".into(),
            (Self::ScanSkip { .. }, Value::Absent) => "scanned".into(),
            (Self::ScanSkip { .. }, _) => "not scanned".into(),
            (Self::Keeper, Value::Absent) => "off".into(),
            (Self::Refresh { .. }, Value::Number { n }) => format!("{n} Hz"),
            (_, Value::Absent) => "not set".into(),
            (Self::Service { .. }, Value::Number { n }) => match START_TYPES.get((n & !DELAYED) as usize) {
                Some(s) if n & DELAYED != 0 => format!("{s}, delayed"),
                Some(s) => (*s).into(),
                None => n.to_string(),
            },
            (_, Value::Bool { on }) => if *on { "on" } else { "off" }.into(),
            (_, Value::Number { n }) => n.to_string(),
            (_, Value::Text { text }) => text.clone(),
            (_, Value::Raw { bytes, .. }) => match (value.as_dword(), value.as_text()) {
                (Some(n), _) if n > 0xFFFF => format!("0x{n:X}"),
                (Some(n), _) => n.to_string(),
                (_, Some(s)) if s.is_empty() => "empty".into(),
                (_, Some(s)) => s,
                _ => format!("0x{}", hex(bytes)),
            },
        }
    }
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Registry { hive, key, name } => {
                let root = if *hive == Hive::Hklm { "HKLM" } else { "HKCU" };
                write!(f, r"{root}\{key}\{}", if name.is_empty() { "(Default)" } else { name })
            }
            Self::Service { name } => write!(f, "service {name}"),
            Self::Power { setting, scheme, .. } => write!(f, "power setting {setting} in plan {scheme}"),
            Self::Task { path } => write!(f, "scheduled task {path}"),
            Self::Boot { element, .. } => write!(f, "boot setting {element}"),
            Self::App { name } => write!(f, "app {name}"),
            Self::Refresh { display } => {
                write!(f, "refresh rate of {}", display.trim_start_matches(r"\\.\"))
            }
            Self::ScanSkip { path } => write!(f, "Defender scan of {path}"),
            Self::Keeper => write!(f, "scheduled task {KEEPER}"),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn values_survive_a_round_trip_byte_for_byte() {
        for v in [
            Value::Absent,
            Value::dword(0xFFFF_FFFF),
            Value::string("two  spaces and ü"),
            Value::Raw { ty: REG_MULTI_SZ, bytes: vec![65, 0, 0, 0, 66, 0, 0, 0, 0, 0] },
            Value::Raw { ty: 0x7FFF, bytes: vec![1, 2, 255] },
            Value::Text { text: "x".into() },
        ] {
            let json = serde_json::to_string(&v).unwrap();
            assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), v, "{json}");
        }
        assert_eq!(Value::string("a  b").as_text().unwrap(), "a  b");
        assert!(serde_json::from_str::<Value>(r#"{"is":"raw","ty":1,"bytes":"abc"}"#).is_err());
    }
}
