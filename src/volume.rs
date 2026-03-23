use std::process::Command;
use std::time::{Duration, Instant};

use dashmap::DashMap;
use openaction::{Instance, InstanceId, OpenActionResult, async_trait};
use serde::{Deserialize, Serialize};

use crate::audio::{AudioBackend, AudioState};

const LONG_PRESS_THRESHOLD: Duration = Duration::from_millis(500);

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct VolumeSettings {
	/// PipeWire/PulseAudio sink ID. Empty or "@DEFAULT_AUDIO_SINK@" for default.
	pub sink_id: String,
	/// Volume step per encoder tick (percentage points).
	pub step: u8,
	/// Maximum volume percentage.
	pub max_volume: u16,
	/// Audio backend: "auto", "wpctl", or "pactl".
	pub backend: String,
	/// Shell command to run on long press (optional).
	#[serde(default)]
	pub long_press_command: String,
}

impl Default for VolumeSettings {
	fn default() -> Self {
		Self {
			sink_id: "@DEFAULT_AUDIO_SINK@".to_string(),
			step: 5,
			max_volume: 100,
			backend: "auto".to_string(),
			long_press_command: String::new(),
		}
	}
}

pub struct VolumeAction {
	press_starts: DashMap<InstanceId, Instant>,
}

impl VolumeAction {
	pub fn new() -> Self {
		Self {
			press_starts: DashMap::new(),
		}
	}
}

fn resolve_backend(settings: &VolumeSettings) -> AudioBackend {
	AudioBackend::parse(&settings.backend).unwrap_or_else(|e| {
		log::warn!("backend resolution failed ({e}), trying auto-detect");
		AudioBackend::detect().unwrap_or(AudioBackend::Wpctl)
	})
}

async fn update_display(instance: &Instance, state: &AudioState) -> OpenActionResult<()> {
	let title = if state.muted {
		"MUTE".to_string()
	} else {
		format!("{}%", state.volume_pct)
	};
	instance.set_title(Some(title), None).await
}

fn run_long_press_command(cmd: &str) {
	if cmd.is_empty() {
		return;
	}
	log::info!("long press: running command: {cmd}");
	let cmd = cmd.to_string();
	tokio::spawn(async move {
		let result = tokio::task::spawn_blocking(move || {
			Command::new("/bin/sh").args(["-c", &cmd]).output()
		})
		.await;
		match result {
			Ok(Ok(output)) => {
				if !output.status.success() {
					let stderr = String::from_utf8_lossy(&output.stderr);
					log::error!("long press command failed: {stderr}");
				}
			}
			Ok(Err(e)) => log::error!("long press command error: {e}"),
			Err(e) => log::error!("long press task join error: {e}"),
		}
	});
}

#[async_trait]
impl openaction::Action for VolumeAction {
	const UUID: &'static str = "info.degois.damien.opendeck.plugins.rotary-volume";
	type Settings = VolumeSettings;

	async fn will_disappear(
		&self,
		instance: &Instance,
		_settings: &Self::Settings,
	) -> OpenActionResult<()> {
		self.press_starts.remove(&instance.instance_id);
		Ok(())
	}

	async fn will_appear(
		&self,
		instance: &Instance,
		settings: &Self::Settings,
	) -> OpenActionResult<()> {
		let backend = resolve_backend(settings);
		let sink_id = settings.sink_id.clone();
		match tokio::task::spawn_blocking(move || backend.get_volume(&sink_id)).await {
			Ok(Ok(state)) => update_display(instance, &state).await?,
			Ok(Err(e)) => {
				log::error!("failed to get volume: {e}");
				instance.set_title(Some("ERR"), None).await?;
			}
			Err(e) => log::error!("spawn_blocking join error: {e}"),
		}
		Ok(())
	}

	async fn dial_rotate(
		&self,
		instance: &Instance,
		settings: &Self::Settings,
		ticks: i16,
		_pressed: bool,
	) -> OpenActionResult<()> {
		let backend = resolve_backend(settings);
		let delta = ticks * settings.step as i16;
		let max = settings.max_volume;
		let sink_id = settings.sink_id.clone();
		log::debug!("dial_rotate: sink_id={sink_id:?} delta={delta} max={max}");
		match tokio::task::spawn_blocking(move || backend.adjust_volume(&sink_id, delta, max)).await
		{
			Ok(Ok(state)) => update_display(instance, &state).await?,
			Ok(Err(e)) => {
				log::error!("failed to adjust volume: {e}");
				instance.show_alert().await?;
			}
			Err(e) => log::error!("spawn_blocking join error: {e}"),
		}
		Ok(())
	}

	async fn dial_down(
		&self,
		instance: &Instance,
		_settings: &Self::Settings,
	) -> OpenActionResult<()> {
		self.press_starts
			.insert(instance.instance_id.clone(), Instant::now());
		Ok(())
	}

	async fn dial_up(
		&self,
		instance: &Instance,
		settings: &Self::Settings,
	) -> OpenActionResult<()> {
		let elapsed = self
			.press_starts
			.remove(&instance.instance_id)
			.map(|(_, start)| start.elapsed())
			.unwrap_or(Duration::ZERO);

		if elapsed >= LONG_PRESS_THRESHOLD {
			run_long_press_command(&settings.long_press_command);
		} else {
			// Short press: toggle mute
			let backend = resolve_backend(settings);
			let sink_id = settings.sink_id.clone();
			match tokio::task::spawn_blocking(move || backend.toggle_mute(&sink_id)).await {
				Ok(Ok(state)) => update_display(instance, &state).await?,
				Ok(Err(e)) => {
					log::error!("failed to toggle mute: {e}");
					instance.show_alert().await?;
				}
				Err(e) => log::error!("spawn_blocking join error: {e}"),
			}
		}
		Ok(())
	}

	async fn did_receive_settings(
		&self,
		instance: &Instance,
		settings: &Self::Settings,
	) -> OpenActionResult<()> {
		// Refresh display when settings change from property inspector
		let backend = resolve_backend(settings);
		let sink_id = settings.sink_id.clone();
		match tokio::task::spawn_blocking(move || backend.get_volume(&sink_id)).await {
			Ok(Ok(state)) => update_display(instance, &state).await?,
			Ok(Err(e)) => log::error!("failed to get volume on settings change: {e}"),
			Err(e) => log::error!("spawn_blocking join error: {e}"),
		}
		Ok(())
	}
}
