//! One place in Windows that holds a setting, and the value it holds.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hive {
    Hklm,
    Hkcu,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Slot {
    /// A registry value. An empty name is the key's default value.
    Registry { hive: Hive, key: Cow<'static, str>, name: Cow<'static, str> },
    /// A service's start type, 0 to 4, plus [`DELAYED`].
    Service { name: Cow<'static, str> },
    /// A plugged-in power setting in one specific power plan.
    Power { scheme: Cow<'static, str>, subgroup: Cow<'static, str>, setting: Cow<'static, str> },
    /// Whether a scheduled task is enabled.
    Task { path: Cow<'static, str> },
    /// An override in one boot entry.
    Boot { entry: Cow<'static, str>, element: Cow<'static, str> },
    /// An app installed for the signed-in user. The value is its family name.
    App { name: Cow<'static, str> },
    /// A display's refresh rate, by Windows' name for the display.
    Refresh { display: Cow<'static, str> },
    /// A folder Defender's real-time scan leaves out.
    ScanSkip { path: Cow<'static, str> },
    /// Stratum's own scheduled task, which sets changes again after a Windows update.
    Keeper,
}

#[inline]
fn cmp_ci(a: &str, b: &str) -> Ordering {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        match x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase()) {
            Ordering::Equal => {}
            ord => return ord,
        }
    }
    ab.len().cmp(&bb.len())
}

#[inline]
fn hash_ci<H: Hasher>(s: &str, state: &mut H) {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut buf = [0u8; 64];
    while i < bytes.len() {
        let n = (bytes.len() - i).min(64);
        for j in 0..n {
            buf[j] = bytes[i + j].to_ascii_lowercase();
        }
        state.write(&buf[..n]);
        i += n;
    }
    state.write_u8(0xff);
}

/// Fast non-cryptographic hasher for internal trusted `HashMap`/`HashSet` lookups (ledger slots,
/// rule IDs, wave conflict detection), eliminating SipHash overhead on hot paths.
#[derive(Default, Clone, Copy)]
pub(crate) struct FastHasher(u64);

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        let mut h = self.0;
        while bytes.len() >= 8 {
            let w = u64::from_ne_bytes(bytes[..8].try_into().unwrap_or([0; 8]));
            h = (h.rotate_left(5) ^ w).wrapping_mul(K);
            bytes = &bytes[8..];
        }
        if bytes.len() >= 4 {
            let w = u64::from(u32::from_ne_bytes(bytes[..4].try_into().unwrap_or([0; 4])));
            h = (h.rotate_left(5) ^ w).wrapping_mul(K);
            bytes = &bytes[4..];
        }
        for &b in bytes {
            h = (h.rotate_left(5) ^ u64::from(b)).wrapping_mul(K);
        }
        self.0 = h;
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(i)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.0 = (self.0.rotate_left(5) ^ (i as u64)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

#[derive(Default, Clone, Copy)]
pub(crate) struct FastBuildHasher;

impl std::hash::BuildHasher for FastBuildHasher {
    type Hasher = FastHasher;
    #[inline]
    fn build_hasher(&self) -> FastHasher {
        FastHasher(0)
    }
}

impl Slot {
    #[inline]
    fn discriminant_ord(&self) -> u8 {
        match self {
            Self::Registry { .. } => 0,
            Self::Service { .. } => 1,
            Self::Power { .. } => 2,
            Self::Task { .. } => 3,
            Self::Boot { .. } => 4,
            Self::App { .. } => 5,
            Self::Refresh { .. } => 6,
            Self::ScanSkip { .. } => 7,
            Self::Keeper => 8,
        }
    }
}

/// Windows registry paths and value names are ASCII case-insensitive, so `Slot::Registry`
/// compares, orders, and hashes `key` and `name` case-insensitively with zero allocations.
impl PartialEq for Slot {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Registry { hive: h1, key: k1, name: n1 },
                Self::Registry { hive: h2, key: k2, name: n2 },
            ) => h1 == h2 && k1.eq_ignore_ascii_case(k2) && n1.eq_ignore_ascii_case(n2),
            (Self::Service { name: a }, Self::Service { name: b }) => a == b,
            (
                Self::Power { scheme: s1, subgroup: g1, setting: k1 },
                Self::Power { scheme: s2, subgroup: g2, setting: k2 },
            ) => s1 == s2 && g1 == g2 && k1 == k2,
            (Self::Task { path: a }, Self::Task { path: b }) => a == b,
            (Self::Boot { entry: e1, element: l1 }, Self::Boot { entry: e2, element: l2 }) => e1 == e2 && l1 == l2,
            (Self::App { name: a }, Self::App { name: b }) => a == b,
            (Self::Refresh { display: a }, Self::Refresh { display: b }) => a == b,
            (Self::ScanSkip { path: a }, Self::ScanSkip { path: b }) => a == b,
            (Self::Keeper, Self::Keeper) => true,
            _ => false,
        }
    }
}

impl Eq for Slot {}

impl PartialOrd for Slot {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Slot {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (
                Self::Registry { hive: h1, key: k1, name: n1 },
                Self::Registry { hive: h2, key: k2, name: n2 },
            ) => h1.cmp(h2).then_with(|| cmp_ci(k1, k2)).then_with(|| cmp_ci(n1, n2)),
            (Self::Service { name: a }, Self::Service { name: b }) => a.cmp(b),
            (
                Self::Power { scheme: s1, subgroup: g1, setting: k1 },
                Self::Power { scheme: s2, subgroup: g2, setting: k2 },
            ) => s1.cmp(s2).then_with(|| g1.cmp(g2)).then_with(|| k1.cmp(k2)),
            (Self::Task { path: a }, Self::Task { path: b }) => a.cmp(b),
            (Self::Boot { entry: e1, element: l1 }, Self::Boot { entry: e2, element: l2 }) => {
                e1.cmp(e2).then_with(|| l1.cmp(l2))
            }
            (Self::App { name: a }, Self::App { name: b }) => a.cmp(b),
            (Self::Refresh { display: a }, Self::Refresh { display: b }) => a.cmp(b),
            (Self::ScanSkip { path: a }, Self::ScanSkip { path: b }) => a.cmp(b),
            (Self::Keeper, Self::Keeper) => Ordering::Equal,
            _ => self.discriminant_ord().cmp(&other.discriminant_ord()),
        }
    }
}

impl Hash for Slot {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.discriminant_ord().hash(state);
        match self {
            Self::Registry { hive, key, name } => {
                hive.hash(state);
                hash_ci(key, state);
                hash_ci(name, state);
            }
            Self::Service { name } => name.hash(state),
            Self::Power { scheme, subgroup, setting } => {
                scheme.hash(state);
                subgroup.hash(state);
                setting.hash(state);
            }
            Self::Task { path } => path.hash(state),
            Self::Boot { entry, element } => {
                entry.hash(state);
                element.hash(state);
            }
            Self::App { name } => name.hash(state),
            Self::Refresh { display } => display.hash(state),
            Self::ScanSkip { path } => path.hash(state),
            Self::Keeper => {}
        }
    }
}

const INLINE_CAP: usize = 22;

/// Small-buffer byte sequence: stores up to 22 bytes inline (zero heap allocations for every
/// DWORD, QWORD, affinity mask, and short UTF-16 string) while keeping `size_of::<Value>() == 32`.
#[derive(Clone)]
pub enum RawBytes {
    Inline { len: u8, buf: [u8; INLINE_CAP] },
    Heap(Box<[u8]>),
}

impl RawBytes {
    #[inline]
    pub fn from_slice(src: &[u8]) -> Self {
        if src.len() <= INLINE_CAP {
            let mut buf = [0u8; INLINE_CAP];
            buf[..src.len()].copy_from_slice(src);
            Self::Inline { len: src.len() as u8, buf }
        } else {
            Self::Heap(src.into())
        }
    }

    #[inline]
    pub fn as_slice(&self) -> &[u8] {
        match self {
            Self::Inline { len, buf } => &buf[..usize::from(*len)],
            Self::Heap(b) => b,
        }
    }
}

impl Deref for RawBytes {
    type Target = [u8];
    #[inline]
    fn deref(&self) -> &[u8] {
        self.as_slice()
    }
}

impl From<Vec<u8>> for RawBytes {
    #[inline]
    fn from(v: Vec<u8>) -> Self {
        if v.len() <= INLINE_CAP {
            Self::from_slice(&v)
        } else {
            Self::Heap(v.into_boxed_slice())
        }
    }
}

impl PartialEq for RawBytes {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl Eq for RawBytes {}

impl fmt::Debug for RawBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_slice(), f)
    }
}

/// Registry data is kept as its raw type and bytes, so any type comes back exactly as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum Value {
    Absent,
    Raw {
        ty: u32,
        #[serde(serialize_with = "to_hex", deserialize_with = "from_hex")]
        bytes: RawBytes,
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
    #[inline]
    pub fn dword(n: u32) -> Self {
        Self::Raw { ty: REG_DWORD, bytes: RawBytes::from_slice(&n.to_le_bytes()) }
    }

    #[inline]
    pub fn qword(n: u64) -> Self {
        Self::Raw { ty: REG_QWORD, bytes: RawBytes::from_slice(&n.to_le_bytes()) }
    }

    #[inline]
    pub fn string(s: &str) -> Self {
        Self::Raw { ty: REG_SZ, bytes: wide_bytes(s) }
    }

    #[inline]
    pub fn number(n: u32) -> Self {
        Self::Number { n }
    }

    #[inline]
    pub fn as_dword(&self) -> Option<u32> {
        match self {
            Self::Raw { ty: REG_DWORD, bytes } => Some(u32::from_le_bytes(bytes.as_slice().try_into().ok()?)),
            Self::Number { n } => Some(*n),
            _ => None,
        }
    }

    pub fn as_text(&self) -> Option<String> {
        match self {
            Self::Raw { ty: REG_SZ | REG_EXPAND_SZ, bytes } => Some(decode_utf16le(bytes)),
            Self::Text { text } => Some(text.clone()),
            _ => None,
        }
    }
}

/// Fast-path ASCII UTF-16LE decoder; falls back to full UTF-16 decoding only for non-ASCII units.
fn decode_utf16le(bytes: &[u8]) -> String {
    let pairs = bytes.as_chunks::<2>().0;
    let mut end = pairs.len();
    while end > 0 && pairs[end - 1] == [0, 0] {
        end -= 1;
    }
    let pairs = &pairs[..end];
    if pairs.iter().all(|&[lo, hi]| hi == 0 && lo < 0x80) {
        let mut out = String::with_capacity(pairs.len());
        for &[lo, _] in pairs {
            out.push(lo as char);
        }
        return out;
    }
    let units: Vec<u16> = pairs.iter().map(|p| u16::from_le_bytes(*p)).collect();
    String::from_utf16_lossy(&units)
}

/// UTF-16LE with a terminating null, the way Windows stores strings.
fn wide_bytes(s: &str) -> RawBytes {
    if s.is_ascii() {
        let byte_len = (s.len() + 1) * 2;
        if byte_len <= INLINE_CAP {
            let mut buf = [0u8; INLINE_CAP];
            for (i, &b) in s.as_bytes().iter().enumerate() {
                buf[i * 2] = b;
            }
            return RawBytes::Inline { len: byte_len as u8, buf };
        }
        let mut out = Vec::with_capacity(byte_len);
        for &b in s.as_bytes() {
            out.push(b);
            out.push(0);
        }
        out.extend_from_slice(&[0, 0]);
        return RawBytes::Heap(out.into_boxed_slice());
    }
    let mut out = Vec::with_capacity((s.len() + 1) * 2);
    for u in s.encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out.extend_from_slice(&[0, 0]);
    RawBytes::from(out)
}

const HEX_LUT: &[u8; 16] = b"0123456789abcdef";

pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX_LUT[(b >> 4) as usize] as char);
        out.push(HEX_LUT[(b & 0x0f) as usize] as char);
    }
    out
}

fn to_hex<S: Serializer>(bytes: &RawBytes, s: S) -> Result<S::Ok, S::Error> {
    let slice = bytes.as_slice();
    // Stack fast-path avoids any heap allocation for common 4/8/32-byte registry values.
    if slice.len() <= 64 {
        let mut buf = [0u8; 128];
        for (i, &b) in slice.iter().enumerate() {
            buf[i * 2] = HEX_LUT[(b >> 4) as usize];
            buf[i * 2 + 1] = HEX_LUT[(b & 0x0f) as usize];
        }
        let text = std::str::from_utf8(&buf[..slice.len() * 2]).unwrap_or("");
        return s.serialize_str(text);
    }
    s.serialize_str(&hex(slice))
}

#[inline]
fn nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn from_hex<'de, D: Deserializer<'de>>(d: D) -> Result<RawBytes, D::Error> {
    struct HexVisitor;
    impl de::Visitor<'_> for HexVisitor {
        type Value = RawBytes;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a hex string")
        }
        fn visit_str<E: de::Error>(self, text: &str) -> Result<RawBytes, E> {
            let bytes = text.as_bytes();
            let bad = || E::custom("expected pairs of hex digits");
            if !bytes.len().is_multiple_of(2) {
                return Err(bad());
            }
            let out_len = bytes.len() / 2;
            if out_len <= INLINE_CAP {
                let mut buf = [0u8; INLINE_CAP];
                for (i, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
                    let hi = nibble(pair[0]).ok_or_else(bad)?;
                    let lo = nibble(pair[1]).ok_or_else(bad)?;
                    buf[i] = (hi << 4) | lo;
                }
                return Ok(RawBytes::Inline { len: out_len as u8, buf });
            }
            let mut out = Vec::with_capacity(out_len);
            for pair in bytes.as_chunks::<2>().0 {
                let hi = nibble(pair[0]).ok_or_else(bad)?;
                let lo = nibble(pair[1]).ok_or_else(bad)?;
                out.push((hi << 4) | lo);
            }
            Ok(RawBytes::Heap(out.into_boxed_slice()))
        }
    }
    d.deserialize_str(HexVisitor)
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
                write!(f, r"{root}\{key}\{}", if name.is_empty() { "(Default)" } else { name.as_ref() })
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
    use std::collections::hash_map::DefaultHasher;

    #[test]
    fn values_survive_a_round_trip_byte_for_byte() {
        for v in [
            Value::Absent,
            Value::dword(0xFFFF_FFFF),
            Value::string("two  spaces and ü"),
            Value::Raw { ty: REG_MULTI_SZ, bytes: vec![65, 0, 0, 0, 66, 0, 0, 0, 0, 0].into() },
            Value::Raw { ty: 0x7FFF, bytes: vec![1, 2, 255].into() },
            Value::Text { text: "x".into() },
        ] {
            let json = serde_json::to_string(&v).unwrap();
            assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), v, "{json}");
        }
        assert_eq!(Value::string("a  b").as_text().unwrap(), "a  b");
        assert!(serde_json::from_str::<Value>(r#"{"is":"raw","ty":1,"bytes":"abc"}"#).is_err());
    }

    #[test]
    fn registry_slots_ignore_ascii_case_in_eq_ord_and_hash() {
        let a = Slot::Registry { hive: Hive::Hklm, key: r"SOFTWARE\Test\Sub".into(), name: "ValueName".into() };
        let b = Slot::Registry { hive: Hive::Hklm, key: r"software\test\sub".into(), name: "valuename".into() };
        assert_eq!(a, b);
        assert_eq!(a.cmp(&b), Ordering::Equal);
        let h = |s: &Slot| {
            let mut d = DefaultHasher::new();
            s.hash(&mut d);
            d.finish()
        };
        assert_eq!(h(&a), h(&b));
    }
}
