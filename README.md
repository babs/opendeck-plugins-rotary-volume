# Rotary Volume

An [OpenDeck](https://github.com/nekename/OpenDeck) plugin to control audio volume via rotary encoder on Linux (PipeWire/PulseAudio).

## Encoder actions

| Event | Action |
|-------|--------|
| Rotate CW | Volume up |
| Rotate CCW | Volume down |
| Short press | Toggle mute |
| Long press (>500ms) | Run configurable shell command |

## Settings

Configurable via the property inspector:

| Setting | Default | Description |
|---------|---------|-------------|
| Sink ID | *(default sink)* | PipeWire sink ID — run `wpctl status` and look under **Sinks** |
| Volume Step | 5% | Percentage change per encoder tick |
| Max Volume | 100% | Volume ceiling |
| Audio Backend | auto | `auto` (prefers wpctl), `wpctl`, or `pactl` |
| Long Press Command | *(none)* | Shell command on long press (e.g. `pavucontrol`) |

> **Note:** PipeWire sink IDs can change across reboots or device reconnects.

## Install

Download the `.zip` from [Releases](../../releases), then in OpenDeck: **Settings > Plugins > Install from file**.

Or manually:

```bash
unzip info.degois.damien.opendeck.plugins.rotary-volume.zip -d ~/.config/opendeck/plugins/
```

## Build from source

Requires Rust toolchain.

```bash
make build           # build binary + assets into dist/
make package         # build + create installable .zip
make install         # build + copy to ~/.config/opendeck/plugins/
```

Debug logging: `RUST_LOG=debug`

## Acknowledgments

CI workflow inspired by [OpenActionPlugins/mpris](https://github.com/OpenActionPlugins/mpris).

## License

MIT
