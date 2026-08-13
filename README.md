# lanwifi

Linux TUI that turns a chosen network link into a Wi-Fi hotspot.

Pick Ethernet (LAN), the current Wi-Fi client, or a tunnel as the internet source. The Wi-Fi radio only broadcasts the SSID. Live interface and per-client usage are shown in the UI.

Linux only. The Wi-Fi adapter must support AP mode.

## Install from a release

Download the archive for your CPU from GitHub Releases, then:

```bash
tar -xzf lanwifi-*-unknown-linux-gnu.tar.gz
cd lanwifi-*
sudo ./lanwifi
```

Or from this repo:

```bash
cargo build --release
./run.sh
```

`run.sh` rebuilds if needed and re-runs with `sudo`.

## Keys

| Key | Action |
| --- | --- |
| `↑` `↓` / `j` `k` | Select the link to share |
| `Enter` / `s` | Start hotspot |
| `x` | Stop hotspot |
| `e` | Edit SSID and password |
| `m` | Toggle `nat` / `bridge` |
| `r` | Refresh |
| `q` | Quit |

Config is stored in `config.toml` next to the binary (see `config.example.toml`). Runtime logs and pid files go under `run/`.

## Dependencies

The binary needs these tools at runtime:

- `create_ap` (from [linux-wifi-hotspot](https://github.com/lakinduakash/linux-wifi-hotspot))
- `hostapd`
- `dnsmasq`
- `iw`
- `ip` (`iproute2`)
- `iptables`
- `nmcli` (`network-manager`)
- `haveged` (optional, avoids the low-entropy warning)

### Arch Linux

```bash
sudo pacman -S --needed hostapd dnsmasq iw iproute2 iptables-nft networkmanager haveged linux-wifi-hotspot
```

### Ubuntu

```bash
sudo apt update
sudo apt install hostapd dnsmasq iw iproute2 iptables network-manager haveged
sudo add-apt-repository ppa:lakinduakash/lwh
sudo apt update
sudo apt install linux-wifi-hotspot
```

Check AP support:

```bash
iw list | grep -A 20 "Supported interface modes"
```

You want a line with `* AP`.

## Build from source

Needs a recent Rust toolchain (`rustc` 1.74+).

```bash
cargo build --release
```

The binary is `target/release/lanwifi`.

## Releases

Push a version tag to publish binaries with GitHub Actions:

```bash
git tag v0.1.0
git push origin v0.1.0
```

That builds `x86_64` and `aarch64` Linux archives and attaches them to the GitHub Release.

## License

MIT
