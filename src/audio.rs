use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

use anyhow::{Context, Result, bail};

#[derive(Debug, Clone)]
pub struct AudioState {
	pub volume_pct: u16,
	pub muted: bool,
}

// Common paths since OpenDeck may launch plugins with a minimal PATH
const WPCTL_CANDIDATES: &[&str] = &["/usr/bin/wpctl", "/usr/local/bin/wpctl", "wpctl"];
const PACTL_CANDIDATES: &[&str] = &["/usr/bin/pactl", "/usr/local/bin/pactl", "pactl"];

static WPCTL_PATH: OnceLock<Option<String>> = OnceLock::new();
static PACTL_PATH: OnceLock<Option<String>> = OnceLock::new();
static DETECTED_BACKEND: OnceLock<Result<AudioBackend, String>> = OnceLock::new();

/// Find a working command path. Prefer absolute paths (check file exists), bare name last.
fn find_cmd(candidates: &[&str]) -> Option<String> {
	for &cmd in candidates {
		if cmd.starts_with('/') {
			// Absolute path: check if the file exists
			if Path::new(cmd).exists() {
				log::debug!("find_cmd: found {cmd} (file exists)");
				return Some(cmd.to_string());
			}
			log::debug!("find_cmd: {cmd} not found on disk");
		} else {
			// Bare name: try running it
			match Command::new(cmd).arg("--version").output() {
				Ok(o) if o.status.success() => {
					log::debug!("find_cmd: found {cmd} in PATH");
					return Some(cmd.to_string());
				}
				Ok(o) => log::debug!("find_cmd: {cmd} exited with {}", o.status),
				Err(e) => log::debug!("find_cmd: {cmd} not in PATH ({e})"),
			}
		}
	}
	None
}

fn wpctl_path() -> Option<&'static str> {
	WPCTL_PATH
		.get_or_init(|| find_cmd(WPCTL_CANDIDATES))
		.as_deref()
}

fn pactl_path() -> Option<&'static str> {
	PACTL_PATH
		.get_or_init(|| find_cmd(PACTL_CANDIDATES))
		.as_deref()
}

#[derive(Debug, Clone, Copy)]
pub enum AudioBackend {
	Wpctl,
	Pactl,
}

impl AudioBackend {
	/// Auto-detect available backend: prefer wpctl (PipeWire), fallback to pactl.
	/// Result is cached after the first call.
	pub fn detect() -> Result<Self> {
		let cached = DETECTED_BACKEND.get_or_init(|| {
			if wpctl_path().is_some() {
				log::info!("detected audio backend: wpctl");
				return Ok(Self::Wpctl);
			}
			if pactl_path().is_some() {
				log::info!("detected audio backend: pactl");
				return Ok(Self::Pactl);
			}
			Err("neither wpctl nor pactl found in PATH or /usr/bin".to_string())
		});
		match cached {
			Ok(backend) => Ok(*backend),
			Err(msg) => bail!("{msg}"),
		}
	}

	pub fn parse(s: &str) -> Result<Self> {
		match s {
			"wpctl" => Ok(Self::Wpctl),
			"pactl" => Ok(Self::Pactl),
			"auto" | "" => Self::detect(),
			other => bail!("unknown audio backend: {other}"),
		}
	}

	fn wpctl_cmd() -> &'static str {
		wpctl_path().unwrap_or("/usr/bin/wpctl")
	}

	fn pactl_cmd() -> &'static str {
		pactl_path().unwrap_or("/usr/bin/pactl")
	}

	/// Resolve sink_id: wpctl uses @DEFAULT_AUDIO_SINK@, pactl uses @DEFAULT_SINK@.
	fn resolve_sink<'a>(&self, sink_id: &'a str) -> &'a str {
		if sink_id.is_empty() || sink_id == "@DEFAULT_AUDIO_SINK@" {
			match self {
				Self::Wpctl => "@DEFAULT_AUDIO_SINK@",
				Self::Pactl => "@DEFAULT_SINK@",
			}
		} else {
			sink_id
		}
	}

	pub fn get_volume(&self, sink_id: &str) -> Result<AudioState> {
		let sink = self.resolve_sink(sink_id);
		log::debug!("get_volume: backend={self:?} sink={sink:?}");
		match self {
			Self::Wpctl => self.wpctl_get_volume(sink),
			Self::Pactl => self.pactl_get_volume(sink),
		}
	}

	pub fn set_volume(&self, sink_id: &str, pct: u16) -> Result<()> {
		let sink = self.resolve_sink(sink_id);
		let vol = format!("{}%", pct);
		log::debug!("set_volume: backend={self:?} sink={sink:?} vol={vol}");
		match self {
			Self::Wpctl => run_cmd(Self::wpctl_cmd(), &["set-volume", sink, &vol]),
			Self::Pactl => run_cmd(Self::pactl_cmd(), &["set-sink-volume", sink, &vol]),
		}
	}

	/// Adjust volume by delta percentage points, clamped to [0, max].
	/// Returns the new state after adjustment.
	pub fn adjust_volume(&self, sink_id: &str, delta: i16, max: u16) -> Result<AudioState> {
		let state = self.get_volume(sink_id)?;
		let new_vol = (state.volume_pct as i16 + delta).clamp(0, max as i16) as u16;
		self.set_volume(sink_id, new_vol)?;
		Ok(AudioState {
			volume_pct: new_vol,
			muted: state.muted,
		})
	}

	pub fn toggle_mute(&self, sink_id: &str) -> Result<AudioState> {
		log::debug!("toggle_mute: backend={self:?} sink_id={sink_id:?}");
		let sink = self.resolve_sink(sink_id);
		match self {
			Self::Wpctl => run_cmd(Self::wpctl_cmd(), &["set-mute", sink, "toggle"])?,
			Self::Pactl => run_cmd(Self::pactl_cmd(), &["set-sink-mute", sink, "toggle"])?,
		}
		self.get_volume(sink_id)
	}

	// -- wpctl helpers --

	/// Parse `wpctl get-volume` output: "Volume: 0.70" or "Volume: 0.70 [MUTED]"
	fn wpctl_get_volume(&self, sink: &str) -> Result<AudioState> {
		let out = run_cmd_output(Self::wpctl_cmd(), &["get-volume", sink])?;
		let muted = out.contains("[MUTED]");
		let vol_str = out
			.strip_prefix("Volume: ")
			.and_then(|s| s.split_whitespace().next())
			.with_context(|| format!("unexpected wpctl output: {out:?}"))?;
		let vol_f: f64 = vol_str.parse().context("failed to parse volume float")?;
		let pct = (vol_f * 100.0).round() as u16;
		Ok(AudioState {
			volume_pct: pct,
			muted,
		})
	}

	// -- pactl helpers --

	/// Parse `pactl get-sink-volume` + `pactl get-sink-mute` output.
	fn pactl_get_volume(&self, sink: &str) -> Result<AudioState> {
		let vol_out = run_cmd_output(Self::pactl_cmd(), &["get-sink-volume", sink])?;
		let mute_out = run_cmd_output(Self::pactl_cmd(), &["get-sink-mute", sink])?;

		// pactl volume output contains percentage like "/ 70% /"
		let pct = vol_out
			.split('/')
			.find_map(|part| {
				let trimmed = part.trim();
				trimmed
					.strip_suffix('%')
					.and_then(|n| n.trim().parse::<u16>().ok())
			})
			.context("failed to parse pactl volume")?;

		let muted = mute_out.contains("yes");

		Ok(AudioState {
			volume_pct: pct,
			muted,
		})
	}
}

fn run_cmd(cmd: &str, args: &[&str]) -> Result<()> {
	log::debug!("exec: {cmd} {}", args.join(" "));
	let status = Command::new(cmd)
		.args(args)
		.output()
		.with_context(|| format!("failed to run {cmd}"))?;
	if !status.status.success() {
		let stderr = String::from_utf8_lossy(&status.stderr);
		bail!("{cmd} failed: {stderr}");
	}
	Ok(())
}

fn run_cmd_output(cmd: &str, args: &[&str]) -> Result<String> {
	log::debug!("exec: {cmd} {}", args.join(" "));
	let output = Command::new(cmd)
		.args(args)
		.output()
		.with_context(|| format!("failed to run {cmd}"))?;
	if !output.status.success() {
		let stderr = String::from_utf8_lossy(&output.stderr);
		bail!("{cmd} failed: {stderr}");
	}
	let stdout = String::from_utf8(output.stdout)?.trim().to_string();
	log::debug!("exec result: {stdout}");
	Ok(stdout)
}
