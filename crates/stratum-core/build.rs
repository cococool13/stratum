//! Compiles `src/rules.json` and `src/myths.json` into static Rust data and a collision-free
//! O(1) rule lookup table at build time, eliminating all runtime JSON parsing and heap allocation.
#![allow(clippy::expect_used)]

use std::env;
use std::fmt::Write;
use std::fs;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/rules.json");
    println!("cargo:rerun-if-changed=src/myths.json");

    let rules_src = fs::read_to_string("src/rules.json").expect("read src/rules.json");
    let myths_src = fs::read_to_string("src/myths.json").expect("read src/myths.json");

    let rules = match parse_json(&rules_src) {
        Json::Array(a) => a,
        _ => panic!("rules.json must be an array"),
    };
    let myths = match parse_json(&myths_src) {
        Json::Array(a) => a,
        _ => panic!("myths.json must be an array"),
    };

    let mut out = String::with_capacity(rules_src.len() * 2);

    // Emit RULES
    let _ = writeln!(out, "pub static RULES: [Rule; {}] = [", rules.len());
    let mut ids: Vec<String> = Vec::with_capacity(rules.len());
    for r in &rules {
        let obj = as_obj(r);
        let id = req_str(obj, "id");
        ids.push(id.to_string());
        let goal = enum_goal(req_str(obj, "goal"));
        let title = req_str(obj, "title");
        let why = req_str(obj, "why");
        let cost = opt_str(obj, "cost");
        let recommended = req_bool(obj, "recommended");
        let risk = enum_risk(req_str(obj, "risk"));
        let takes = enum_takes(req_str(obj, "takes"));
        let basis = enum_basis(req_str(obj, "basis"));
        let source = opt_str(obj, "source");
        let needs = opt_arr(obj, "needs");
        let blocked_by = opt_arr(obj, "blocked_by");
        let actions = req_arr(obj, "actions");

        // Validate no unknown fields (preserves #[serde(deny_unknown_fields)]).
        for (k, _) in obj {
            assert!(
                matches!(
                    k.as_str(),
                    "id" | "goal"
                        | "title"
                        | "why"
                        | "cost"
                        | "recommended"
                        | "risk"
                        | "takes"
                        | "basis"
                        | "source"
                        | "needs"
                        | "blocked_by"
                        | "actions"
                ),
                "unknown field in rules.json: {k}"
            );
        }

        let _ = writeln!(out, "    Rule {{");
        let _ = writeln!(out, "        id: {id:?},");
        let _ = writeln!(out, "        goal: Goal::{goal},");
        let _ = writeln!(out, "        title: {title:?},");
        let _ = writeln!(out, "        why: {why:?},");
        match cost {
            Some(c) => {
                let _ = writeln!(out, "        cost: Some({c:?}),");
            }
            None => {
                let _ = writeln!(out, "        cost: None,");
            }
        }
        let _ = writeln!(out, "        recommended: {recommended},");
        let _ = writeln!(out, "        risk: Risk::{risk},");
        let _ = writeln!(out, "        takes: Takes::{takes},");
        let _ = writeln!(out, "        basis: Basis::{basis},");
        match source {
            Some(s) => {
                let _ = writeln!(out, "        source: Some({s:?}),");
            }
            None => {
                let _ = writeln!(out, "        source: None,");
            }
        }
        let _ = write!(out, "        needs: &[");
        for n in needs {
            let _ = write!(out, "{}, ", emit_need(n));
        }
        let _ = writeln!(out, "],");
        let _ = write!(out, "        blocked_by: &[");
        for b in blocked_by {
            let _ = write!(out, "AntiCheat::{}, ", enum_anticheat(as_str(b)));
        }
        let _ = writeln!(out, "],");
        let _ = writeln!(out, "        actions: &[");
        for a in actions {
            let _ = writeln!(out, "            {},", emit_action(a));
        }
        let _ = writeln!(out, "        ],");
        let _ = writeln!(out, "    }},");
    }
    let _ = writeln!(out, "];\n");

    // Emit MYTHS
    let _ = writeln!(out, "pub static MYTHS: [Myth; {}] = [", myths.len());
    for m in &myths {
        let obj = as_obj(m);
        for (k, _) in obj {
            assert!(
                matches!(k.as_str(), "id" | "claim" | "verdict" | "truth" | "seen_as" | "source"),
                "unknown field in myths.json: {k}"
            );
        }
        let id = req_str(obj, "id");
        let claim = req_str(obj, "claim");
        let verdict = match req_str(obj, "verdict") {
            "harmful" => "Harmful",
            "no_effect" => "NoEffect",
            "depends" => "Depends",
            v => panic!("unknown verdict: {v}"),
        };
        let truth = req_str(obj, "truth");
        let seen_as = req_arr(obj, "seen_as");
        let source = opt_str(obj, "source");

        let _ = writeln!(out, "    Myth {{");
        let _ = writeln!(out, "        id: {id:?},");
        let _ = writeln!(out, "        claim: {claim:?},");
        let _ = writeln!(out, "        verdict: Verdict::{verdict},");
        let _ = writeln!(out, "        truth: {truth:?},");
        let _ = write!(out, "        seen_as: &[");
        for s in seen_as {
            let _ = write!(out, "{:?}, ", as_str(s));
        }
        let _ = writeln!(out, "],");
        match source {
            Some(s) => {
                let _ = writeln!(out, "        source: Some({s:?}),");
            }
            None => {
                let _ = writeln!(out, "        source: None,");
            }
        }
        let _ = writeln!(out, "    }},");
    }
    let _ = writeln!(out, "];\n");

    // Guard against duplicate IDs before searching for a collision-free seed (would loop forever).
    {
        let mut uniq = std::collections::HashSet::with_capacity(ids.len());
        for id in &ids {
            assert!(uniq.insert(id.as_str()), "duplicate rule id in rules.json: {id}");
        }
    }

    // Find a collision-free hash seed for O(1) rule lookup in a power-of-two table.
    let table_len = (ids.len() * 4).next_power_of_two().max(256);
    let mask = table_len - 1;
    let mut seed = 0u64;
    let mut table = vec![u16::MAX; table_len];
    'search: loop {
        table.fill(u16::MAX);
        let mut ok = true;
        for (idx, id) in ids.iter().enumerate() {
            let slot = (hash_id(id.as_bytes(), seed) as usize) & mask;
            if table[slot] != u16::MAX {
                ok = false;
                break;
            }
            table[slot] = u16::try_from(idx).expect("too many rules");
        }
        if ok {
            break 'search;
        }
        seed += 1;
    }

    let _ = writeln!(out, "const RULE_HASH_SEED: u64 = {seed};");
    let _ = writeln!(out, "const RULE_HASH_MASK: usize = {mask};");
    let _ = writeln!(out, "static RULE_TABLE: [u16; {table_len}] = [");
    for chunk in table.chunks(16) {
        let _ = write!(out, "    ");
        for &v in chunk {
            let _ = write!(out, "{v}, ");
        }
        let _ = writeln!(out);
    }
    let _ = writeln!(out, "];\n");
    let _ = writeln!(
        out,
        "#[inline]\nfn hash_id(bytes: &[u8], seed: u64) -> u64 {{\n    let mut h = 0xcbf2_9ce4_8422_2325_u64 ^ seed;\n    let mut i = 0;\n    while i < bytes.len() {{\n        h ^= bytes[i] as u64;\n        h = h.wrapping_mul(0x0000_0100_0000_01b3);\n        i += 1;\n    }}\n    h ^ (h >> 32)\n}}"
    );

    let out_dir = env::var("OUT_DIR").expect("OUT_DIR");
    fs::write(Path::new(&out_dir).join("catalog_gen.rs"), out).expect("write catalog_gen.rs");
}

fn hash_id(bytes: &[u8], seed: u64) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64 ^ seed;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^ (h >> 32)
}

fn enum_goal(s: &str) -> &'static str {
    match s {
        "repair" => "Repair",
        "games" => "Games",
        "privacy" => "Privacy",
        "cleanup" => "Cleanup",
        "look" => "Look",
        "experiments" => "Experiments",
        "security" => "Security",
        other => panic!("unknown goal: {other}"),
    }
}

fn enum_risk(s: &str) -> &'static str {
    match s {
        "safe" => "Safe",
        "trade_off" => "TradeOff",
        "security" => "Security",
        other => panic!("unknown risk: {other}"),
    }
}

fn enum_takes(s: &str) -> &'static str {
    match s {
        "now" => "Now",
        "relaunch" => "Relaunch",
        "sign_in" => "SignIn",
        "restart" => "Restart",
        other => panic!("unknown takes: {other}"),
    }
}

fn enum_basis(s: &str) -> &'static str {
    match s {
        "microsoft" => "Microsoft",
        "vendor" => "Vendor",
        "community" => "Community",
        "preference" => "Preference",
        other => panic!("unknown basis: {other}"),
    }
}

fn enum_anticheat(s: &str) -> &'static str {
    match s {
        "vanguard" => "Vanguard",
        "faceit" => "Faceit",
        "javelin" => "Javelin",
        "ricochet" => "Ricochet",
        other => panic!("unknown anti_cheat: {other}"),
    }
}

fn enum_target(s: &str) -> &'static str {
    match s {
        "gpu" => "Gpu",
        "mouse_usb" => "MouseUsb",
        "ethernet" => "Ethernet",
        "storage" => "Storage",
        other => panic!("unknown target: {other}"),
    }
}

fn enum_hive(s: &str) -> &'static str {
    match s {
        "hklm" => "Hklm",
        "hkcu" => "Hkcu",
        other => panic!("unknown hive: {other}"),
    }
}

fn emit_need(v: &Json) -> String {
    match v {
        Json::Str(s) => match s.as_str() {
            "desktop" => "Need::Desktop".into(),
            "hybrid" => "Need::Hybrid".into(),
            "split_cache" => "Need::SplitCache".into(),
            "not_split_cache" => "Need::NotSplitCache".into(),
            "tamper_off" => "Need::TamperOff".into(),
            other => panic!("unknown need: {other}"),
        },
        Json::Object(o) => {
            assert_eq!(o.len(), 1, "invalid need object");
            let (k, val) = &o[0];
            match k.as_str() {
                "has" => format!("Need::Has(AntiCheat::{})", enum_anticheat(as_str(val))),
                "build" => format!("Need::Build({})", as_u64(val)),
                "threads" => format!("Need::Threads({})", as_u64(val)),
                other => panic!("unknown need key: {other}"),
            }
        }
        _ => panic!("invalid need"),
    }
}

fn emit_u32_slice(arr: &[Json]) -> String {
    let mut s = String::from("&[");
    for v in arr {
        let _ = write!(s, "{}, ", as_u64(v));
    }
    s.push(']');
    s
}

fn check_fields(o: &[(String, Json)], allowed: &[&str], ctx: &str) {
    for (k, _) in o {
        assert!(allowed.contains(&k.as_str()), "unknown field `{k}` in {ctx}");
    }
}

fn emit_action(v: &Json) -> String {
    let o = as_obj(v);
    let kind = req_str(o, "do");
    match kind {
        "registry" => {
            check_fields(o, &["do", "hive", "key", "name", "dword", "qword", "text", "same"], "registry action");
            let hive = enum_hive(req_str(o, "hive"));
            let key = req_str(o, "key");
            let name = req_str(o, "name");
            let count = usize::from(find(o, "dword").is_some())
                + usize::from(find(o, "qword").is_some())
                + usize::from(find(o, "text").is_some());
            assert_eq!(count, 1, "registry action must specify exactly one of dword/qword/text");
            let data = if let Some(d) = find(o, "dword") {
                format!("Data::Dword {{ dword: {} }}", as_u64(d))
            } else if let Some(q) = find(o, "qword") {
                format!("Data::Qword {{ qword: {} }}", as_u64(q))
            } else if let Some(t) = find(o, "text") {
                format!("Data::Text {{ text: {:?} }}", as_str(t))
            } else {
                panic!("registry action missing data")
            };
            let same = emit_u32_slice(opt_arr(o, "same"));
            format!("Action::Registry {{ hive: Hive::{hive}, key: {key:?}, name: {name:?}, data: {data}, same: {same} }}")
        }
        "list_item" => {
            check_fields(o, &["do", "hive", "key", "name", "item", "value"], "list_item action");
            let hive = enum_hive(req_str(o, "hive"));
            let key = req_str(o, "key");
            let name = req_str(o, "name");
            let item = req_str(o, "item");
            let value = req_str(o, "value");
            format!("Action::ListItem {{ hive: Hive::{hive}, key: {key:?}, name: {name:?}, item: {item:?}, value: {value:?} }}")
        }
        "clear" => {
            check_fields(o, &["do", "hive", "key", "name", "when"], "clear action");
            let hive = enum_hive(req_str(o, "hive"));
            let key = req_str(o, "key");
            let name = req_str(o, "name");
            let when = emit_u32_slice(opt_arr(o, "when"));
            format!("Action::Clear {{ hive: Hive::{hive}, key: {key:?}, name: {name:?}, when: {when} }}")
        }
        "service" => {
            check_fields(o, &["do", "name", "start"], "service action");
            let name = req_str(o, "name");
            let start = req_u64(o, "start");
            format!("Action::Service {{ name: {name:?}, start: {start} }}")
        }
        "power" => {
            check_fields(o, &["do", "subgroup", "setting", "value", "above"], "power action");
            let subgroup = req_str(o, "subgroup");
            let setting = req_str(o, "setting");
            let value = req_u64(o, "value");
            let above = match find(o, "above") {
                Some(Json::Null) | None => "None".into(),
                Some(v) => format!("Some({})", as_u64(v)),
            };
            format!("Action::Power {{ subgroup: {subgroup:?}, setting: {setting:?}, value: {value}, above: {above} }}")
        }
        "task" => {
            check_fields(o, &["do", "path", "enabled"], "task action");
            let path = req_str(o, "path");
            let enabled = req_bool(o, "enabled");
            format!("Action::Task {{ path: {path:?}, enabled: {enabled} }}")
        }
        "boot_default" => {
            check_fields(o, &["do", "element"], "boot_default action");
            let element = req_str(o, "element");
            format!("Action::BootDefault {{ element: {element:?} }}")
        }
        "remove_app" => {
            check_fields(o, &["do", "name"], "remove_app action");
            let name = req_str(o, "name");
            format!("Action::RemoveApp {{ name: {name:?} }}")
        }
        "device" => {
            check_fields(o, &["do", "target", "key", "name", "dword"], "device action");
            let target = enum_target(req_str(o, "target"));
            let key = req_str(o, "key");
            let name = req_str(o, "name");
            let dword = req_u64(o, "dword");
            format!("Action::Device {{ target: Target::{target}, key: {key:?}, name: {name:?}, dword: {dword} }}")
        }
        "driver" => {
            check_fields(o, &["do", "target", "name", "text"], "driver action");
            let target = enum_target(req_str(o, "target"));
            let name = req_str(o, "name");
            let text = req_str(o, "text");
            format!("Action::Driver {{ target: Target::{target}, name: {name:?}, text: {text:?} }}")
        }
        "gpu_driver" => {
            check_fields(o, &["do", "vendor", "name", "dword"], "gpu_driver action");
            let vendor = req_str(o, "vendor");
            let name = req_str(o, "name");
            let dword = req_u64(o, "dword");
            format!("Action::GpuDriver {{ vendor: {vendor:?}, name: {name:?}, dword: {dword} }}")
        }
        "top_refresh" => {
            check_fields(o, &["do"], "top_refresh action");
            "Action::TopRefresh".into()
        }
        "skip_game_scans" => {
            check_fields(o, &["do"], "skip_game_scans action");
            "Action::SkipGameScans".into()
        }
        "keep_after_updates" => {
            check_fields(o, &["do"], "keep_after_updates action");
            "Action::KeepAfterUpdates".into()
        }
        "interrupt_core" => {
            check_fields(o, &["do", "target"], "interrupt_core action");
            let target = enum_target(req_str(o, "target"));
            format!("Action::InterruptCore {{ target: Target::{target} }}")
        }
        other => panic!("unknown action: {other}"),
    }
}

// --- Tiny zero-dependency JSON parser for build.rs ---

enum Json {
    Null,
    Bool(bool),
    Num(u64),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

fn parse_json(src: &str) -> Json {
    let mut p = Parser { b: src.as_bytes(), i: 0 };
    let v = p.value();
    p.ws();
    assert_eq!(p.i, p.b.len(), "trailing bytes in JSON");
    v
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }

    fn peek(&mut self) -> u8 {
        self.ws();
        assert!(self.i < self.b.len(), "unexpected end of JSON");
        self.b[self.i]
    }

    fn value(&mut self) -> Json {
        match self.peek() {
            b'"' => Json::Str(self.string()),
            b'[' => {
                self.i += 1;
                let mut out = Vec::new();
                if self.peek() == b']' {
                    self.i += 1;
                    return Json::Array(out);
                }
                loop {
                    out.push(self.value());
                    match self.peek() {
                        b',' => self.i += 1,
                        b']' => {
                            self.i += 1;
                            return Json::Array(out);
                        }
                        c => panic!("unexpected byte {} in array", c as char),
                    }
                }
            }
            b'{' => {
                self.i += 1;
                let mut out: Vec<(String, Json)> = Vec::new();
                if self.peek() == b'}' {
                    self.i += 1;
                    return Json::Object(out);
                }
                loop {
                    let k = self.string();
                    assert!(!out.iter().any(|(prev, _)| prev == &k), "duplicate JSON key `{k}`");
                    assert_eq!(self.peek(), b':');
                    self.i += 1;
                    let v = self.value();
                    out.push((k, v));
                    match self.peek() {
                        b',' => self.i += 1,
                        b'}' => {
                            self.i += 1;
                            return Json::Object(out);
                        }
                        c => panic!("unexpected byte {} in object", c as char),
                    }
                }
            }
            b't' => {
                assert!(self.b[self.i..].starts_with(b"true"), "invalid literal");
                self.i += 4;
                Json::Bool(true)
            }
            b'f' => {
                assert!(self.b[self.i..].starts_with(b"false"), "invalid literal");
                self.i += 5;
                Json::Bool(false)
            }
            b'n' => {
                assert!(self.b[self.i..].starts_with(b"null"), "invalid literal");
                self.i += 4;
                Json::Null
            }
            b'0'..=b'9' => {
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                let s = std::str::from_utf8(&self.b[start..self.i]).expect("utf8 num");
                Json::Num(s.parse().expect("u64"))
            }
            c => panic!("unexpected byte {} at {}", c as char, self.i),
        }
    }

    fn hex4(&mut self) -> u16 {
        assert!(self.i + 4 <= self.b.len(), "truncated unicode escape");
        let hex = std::str::from_utf8(&self.b[self.i..self.i + 4]).expect("hex");
        self.i += 4;
        u16::from_str_radix(hex, 16).expect("unicode escape")
    }

    fn string(&mut self) -> String {
        assert_eq!(self.peek(), b'"');
        self.i += 1;
        let mut out = String::new();
        while self.i < self.b.len() {
            let start = self.i;
            while self.i < self.b.len() && self.b[self.i] != b'"' && self.b[self.i] != b'\\' {
                self.i += 1;
            }
            out.push_str(std::str::from_utf8(&self.b[start..self.i]).expect("utf8 str"));
            assert!(self.i < self.b.len(), "unterminated string");
            if self.b[self.i] == b'"' {
                self.i += 1;
                return out;
            }
            self.i += 1;
            assert!(self.i < self.b.len(), "truncated escape");
            match self.b[self.i] {
                b'"' => {
                    out.push('"');
                    self.i += 1;
                }
                b'\\' => {
                    out.push('\\');
                    self.i += 1;
                }
                b'/' => {
                    out.push('/');
                    self.i += 1;
                }
                b'b' => {
                    out.push('\x08');
                    self.i += 1;
                }
                b'f' => {
                    out.push('\x0c');
                    self.i += 1;
                }
                b'n' => {
                    out.push('\n');
                    self.i += 1;
                }
                b'r' => {
                    out.push('\r');
                    self.i += 1;
                }
                b't' => {
                    out.push('\t');
                    self.i += 1;
                }
                b'u' => {
                    self.i += 1;
                    let u1 = self.hex4();
                    if (0xd800..=0xdbff).contains(&u1) {
                        assert!(self.i + 2 <= self.b.len() && &self.b[self.i..self.i + 2] == b"\\u", "unpaired high surrogate");
                        self.i += 2;
                        let u2 = self.hex4();
                        assert!((0xdc00..=0xdfff).contains(&u2), "invalid low surrogate");
                        let cp = 0x10000 + ((u32::from(u1 - 0xd800) << 10) | u32::from(u2 - 0xdc00));
                        out.push(char::from_u32(cp).expect("surrogate pair"));
                    } else {
                        out.push(char::from_u32(u32::from(u1)).expect("char"));
                    }
                }
                c => panic!("unsupported escape \\{}", c as char),
            }
        }
        panic!("unterminated string");
    }
}

fn find<'a>(obj: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    obj.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn as_obj(v: &Json) -> &[(String, Json)] {
    match v {
        Json::Object(o) => o,
        _ => panic!("expected object"),
    }
}

fn as_str(v: &Json) -> &str {
    match v {
        Json::Str(s) => s,
        _ => panic!("expected string"),
    }
}

fn as_u64(v: &Json) -> u64 {
    match v {
        Json::Num(n) => *n,
        _ => panic!("expected number"),
    }
}

fn req_str<'a>(obj: &'a [(String, Json)], key: &str) -> &'a str {
    as_str(find(obj, key).unwrap_or_else(|| panic!("missing {key}")))
}

fn opt_str<'a>(obj: &'a [(String, Json)], key: &str) -> Option<&'a str> {
    match find(obj, key) {
        None | Some(Json::Null) => None,
        Some(v) => Some(as_str(v)),
    }
}

fn req_bool(obj: &[(String, Json)], key: &str) -> bool {
    match find(obj, key).unwrap_or_else(|| panic!("missing {key}")) {
        Json::Bool(b) => *b,
        _ => panic!("{key} not bool"),
    }
}

fn req_u64(obj: &[(String, Json)], key: &str) -> u64 {
    as_u64(find(obj, key).unwrap_or_else(|| panic!("missing {key}")))
}

fn req_arr<'a>(obj: &'a [(String, Json)], key: &str) -> &'a [Json] {
    match find(obj, key).unwrap_or_else(|| panic!("missing {key}")) {
        Json::Array(a) => a,
        _ => panic!("{key} not array"),
    }
}

fn opt_arr<'a>(obj: &'a [(String, Json)], key: &str) -> &'a [Json] {
    match find(obj, key) {
        None | Some(Json::Null) => &[],
        Some(Json::Array(a)) => a,
        _ => panic!("{key} not array"),
    }
}
