//! Reads machine metadata from MAME's `-listxml` output, with a JSON cache keyed by MAME version.

use anyhow::{Context, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MachineInfo {
    pub description: String,
    pub year: Option<String>,
    pub manufacturer: Option<String>,
    pub clone_of: Option<String>,
    /// Emulation status: "good", "imperfect" or "preliminary" (not working).
    #[serde(default)]
    pub status: Option<String>,
    /// BIOS sets, devices, mechanical and non-runnable machines: not something to list as a game.
    #[serde(default)]
    pub not_game: bool,
}

/// Bump when MachineInfo gains fields, so old caches are rebuilt.
const CACHE_FORMAT: u32 = 2;

#[derive(Serialize, Deserialize)]
struct Cache {
    #[serde(default)]
    format: u32,
    version: String,
    machines: HashMap<String, MachineInfo>,
}

pub fn load(
    exe: &Path,
    working_dir: Option<&Path>,
    cache_path: &Path,
    status: impl Fn(&str),
) -> Result<HashMap<String, MachineInfo>> {
    let version = mame_version(exe, working_dir)?;

    if let Ok(bytes) = std::fs::read(cache_path) {
        if let Ok(cache) = serde_json::from_slice::<Cache>(&bytes) {
            if cache.version == version && cache.format == CACHE_FORMAT {
                return Ok(cache.machines);
            }
        }
    }

    status(&format!(
        "Reading MAME {version} machine list (first run only)…"
    ));
    let mut child = command(exe, working_dir)
        .arg("-listxml")
        .stdout(Stdio::piped())
        .spawn()
        .with_context(|| format!("running {} -listxml", exe.display()))?;
    let stdout = child.stdout.take().context("no stdout from MAME")?;
    let machines = parse_listxml(BufReader::with_capacity(1 << 16, stdout));
    let _ = child.wait();
    let machines = machines?;

    if let Some(parent) = cache_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let cache = Cache {
        format: CACHE_FORMAT,
        version,
        machines,
    };
    if let Ok(json) = serde_json::to_vec(&cache) {
        let _ = std::fs::write(cache_path, json);
    }
    Ok(cache.machines)
}

fn mame_version(exe: &Path, working_dir: Option<&Path>) -> Result<String> {
    let out = command(exe, working_dir)
        .arg("-version")
        .stdout(Stdio::piped())
        .output()
        .with_context(|| format!("running {}", exe.display()))?;
    let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
    anyhow::ensure!(!v.is_empty(), "{} -version printed nothing", exe.display());
    Ok(v)
}

fn command(exe: &Path, working_dir: Option<&Path>) -> Command {
    let mut c = Command::new(exe);
    if let Some(wd) = working_dir {
        c.current_dir(wd);
    }
    c.stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

#[derive(Clone, Copy)]
enum Field {
    Description,
    Year,
    Manufacturer,
}

pub fn parse_listxml(input: impl BufRead) -> Result<HashMap<String, MachineInfo>> {
    let mut reader = Reader::from_reader(input);
    reader.config_mut().trim_text(true);

    let mut machines = HashMap::new();
    let mut buf = Vec::new();
    let mut current: Option<(String, MachineInfo)> = None;
    let mut field: Option<Field> = None;
    let mut depth = 0usize; // element depth below the current <machine>

    loop {
        match reader.read_event_into(&mut buf)? {
            Event::Start(e) => {
                if current.is_some() {
                    depth += 1;
                    field = match (depth, e.name().as_ref()) {
                        (1, b"description") => Some(Field::Description),
                        (1, b"year") => Some(Field::Year),
                        (1, b"manufacturer") => Some(Field::Manufacturer),
                        _ => None,
                    };
                } else if e.name().as_ref() == b"machine" || e.name().as_ref() == b"game" {
                    let mut name = String::new();
                    let mut info = MachineInfo::default();
                    for a in e.attributes().flatten() {
                        let v = a.unescape_value()?.into_owned();
                        match a.key.as_ref() {
                            b"name" => name = v,
                            b"cloneof" => info.clone_of = Some(v),
                            b"isbios" | b"isdevice" | b"ismechanical" if v == "yes" => {
                                info.not_game = true
                            }
                            b"runnable" if v == "no" => info.not_game = true,
                            _ => {}
                        }
                    }
                    current = Some((name, info));
                    depth = 0;
                    field = None;
                }
            }
            Event::Empty(e) if depth == 0 && e.name().as_ref() == b"driver" => {
                if let Some((_, info)) = current.as_mut() {
                    for a in e.attributes().flatten() {
                        if a.key.as_ref() == b"status" {
                            info.status = Some(a.unescape_value()?.into_owned());
                        }
                    }
                }
            }
            Event::Text(t) => {
                if let (Some((_, info)), Some(f)) = (current.as_mut(), field) {
                    let s = t.unescape()?.into_owned();
                    match f {
                        Field::Description => info.description.push_str(&s),
                        Field::Year => info.year = Some(s),
                        Field::Manufacturer => info.manufacturer = Some(s),
                    }
                }
            }
            Event::End(_) => {
                if current.is_some() {
                    if depth == 0 {
                        let (name, mut info) = current.take().unwrap();
                        if info.description.is_empty() {
                            info.description = name.clone();
                        }
                        machines.insert(name, info);
                    } else {
                        depth -= 1;
                        field = None;
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(machines)
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0"?>
<mame build="0.270">
  <machine name="pacman" sourcefile="pacman.cpp" cloneof="puckman" romof="puckman">
    <description>Pac-Man (Midway)</description>
    <year>1980</year>
    <manufacturer>Namco (Midway license)</manufacturer>
    <rom name="pacman.6e" size="4096"/>
    <slot name="x"><slotoption name="y" devname="z"/></slot>
    <driver status="good"/>
  </machine>
  <machine name="neogeo" isbios="yes">
    <description>Neo-Geo MV-6F</description>
    <year>1990</year>
    <manufacturer>SNK</manufacturer>
  </machine>
  <machine name="dkong">
    <description>Donkey Kong (US set 1) &amp; more</description>
    <year>1981</year>
    <manufacturer>Nintendo of America</manufacturer>
    <driver status="preliminary"/>
  </machine>
  <machine name="pinball" ismechanical="yes">
    <description>Some Pinball</description>
  </machine>
</mame>"#;

    #[test]
    fn parses_machines() {
        let m = parse_listxml(XML.as_bytes()).unwrap();
        assert_eq!(m.len(), 4);
        assert_eq!(m["pacman"].status.as_deref(), Some("good"));
        assert_eq!(m["dkong"].status.as_deref(), Some("preliminary"));
        assert!(m["pinball"].not_game);
        let p = &m["pacman"];
        assert_eq!(p.description, "Pac-Man (Midway)");
        assert_eq!(p.year.as_deref(), Some("1980"));
        assert_eq!(p.manufacturer.as_deref(), Some("Namco (Midway license)"));
        assert_eq!(p.clone_of.as_deref(), Some("puckman"));
        assert!(!p.not_game);
        assert!(m["neogeo"].not_game);
        assert_eq!(m["dkong"].description, "Donkey Kong (US set 1) & more");
        assert_eq!(m["dkong"].clone_of, None);
    }
}
