//! Starts an emulator for a game and reports back when it exits.

use crate::config::EmulatorConfig;
use crate::library::Game;
use anyhow::{Context, Result};
use eframe::egui;
use std::process::{Command, ExitStatus};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

pub struct ExitInfo {
    pub elapsed: Duration,
    pub status: std::io::Result<ExitStatus>,
}

pub struct Launched {
    pub pid: u32,
    pub rx: Receiver<ExitInfo>,
}

pub fn launch(emu: &EmulatorConfig, game: &Game, ctx: egui::Context) -> Result<Launched> {
    let mut cmd = Command::new(&emu.executable);
    cmd.args(emu.args.iter().map(|a| expand(a, game)));
    if let Some(wd) = emu.working_dir.clone().or_else(|| {
        emu.executable
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Into::into)
    }) {
        cmd.current_dir(wd);
    }

    let mut child = cmd
        .spawn()
        .with_context(|| format!("Couldn't start {}", emu.executable.display()))?;

    let pid = child.id();
    let (tx, rx) = mpsc::channel();
    let start = Instant::now();
    thread::spawn(move || {
        let status = child.wait();
        let _ = tx.send(ExitInfo {
            elapsed: start.elapsed(),
            status,
        });
        ctx.request_repaint();
    });
    Ok(Launched { pid, rx })
}

/// Force-quits a running emulator and anything it started.
pub fn kill(pid: u32) -> Result<()> {
    #[cfg(windows)]
    let status =
        hidden(Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"])).status();
    #[cfg(not(windows))]
    let status = Command::new("kill").args(["-9", &pid.to_string()]).status();
    anyhow::ensure!(status?.success(), "couldn't kill process {pid}");
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Power {
    Restart,
    Shutdown,
}

pub fn power(p: Power) -> Result<()> {
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("shutdown");
        c.args([if p == Power::Restart { "/r" } else { "/s" }, "/t", "0"]);
        hidden(&mut c);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new("systemctl");
        c.arg(if p == Power::Restart {
            "reboot"
        } else {
            "poweroff"
        });
        c
    };
    let status = cmd.status().context("couldn't run the shutdown command")?;
    anyhow::ensure!(status.success(), "shutdown command failed ({status})");
    Ok(())
}

/// Keeps a console window from flashing up for a helper command on Windows.
pub fn hide_console(c: &mut Command) {
    #[cfg(windows)]
    hidden(c);
    #[cfg(not(windows))]
    let _ = c;
}

#[cfg(windows)]
fn hidden(c: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    c.creation_flags(CREATE_NO_WINDOW)
}

pub fn expand(arg: &str, game: &Game) -> String {
    let file = game
        .path
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = game
        .path
        .parent()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    arg.replace("{path}", &game.path.to_string_lossy())
        .replace("{name}", &game.id)
        .replace("{file}", &file)
        .replace("{rom_dir}", &dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn expands_placeholders() {
        let path: PathBuf = ["roms", "sf2.zip"].iter().collect();
        let g = Game {
            key: "MAME/sf2".into(),
            id: "sf2".into(),
            title: "Street Fighter II".into(),
            sort_title: String::new(),
            year: None,
            manufacturer: None,
            clone_of: None,
            path: path.clone(),
            emulator: 0,
            snap: None,
            status: None,
            category: None,
            mature: false,
        };
        assert_eq!(expand("{name}", &g), "sf2");
        assert_eq!(expand("{file}", &g), "sf2.zip");
        assert_eq!(expand("{rom_dir}", &g), "roms");
        assert_eq!(
            expand("-rom={path}", &g),
            format!("-rom={}", path.display())
        );
    }
}
