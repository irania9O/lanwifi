# lanwifi

Linux TUI that turns a chosen network link into a Wi-Fi hotspot.

Pick Ethernet (LAN), the current Wi-Fi client, or a tunnel as the internet source. The Wi-Fi radio only broadcasts the SSID. Live interface and per-client usage are shown in the UI.

Linux only. The Wi-Fi adapter must support AP mode.

## Install from a GitHub Release

Each tagged release publishes packages for `x86_64` and `aarch64`.

The TUI itself is a single binary. Creating a real hotspot still needs system tools (`hostapd`, `dnsmasq`, `iw`, `create_ap`). Those cannot be bundled reliably. Distro packages install them automatically.

### Standalone binary

Download `lanwifi-<version>-x86_64` (or `aarch64`) from the release, then:

```bash
chmod +x lanwifi-*-x86_64
sudo ./lanwifi-*-x86_64
```

You still need the hotspot tools on the machine (`linux-wifi-hotspot` / `hostapd` / `dnsmasq`).

### Ubuntu / Debian (`.deb`)

```bash
sudo apt install ./lanwifi_*_amd64.deb
# or on ARM:
sudo apt install ./lanwifi_*_arm64.deb
```

You still need `create_ap` (not in default Ubuntu repos):

```bash
sudo add-apt-repository ppa:lakinduakash/lwh
sudo apt update
sudo apt install linux-wifi-hotspot
```

### Arch Linux / paru

Prebuilt binary (no Rust compile):

```bash
paru -S lanwifi-bin
```

Build latest git:

```bash
paru -S lanwifi-git
```

Until those names are on the AUR, install from this repo:

```bash
cd packaging/aur/lanwifi-bin
makepkg -si
```

`paru` will pull runtime tools (`hostapd`, `dnsmasq`, `linux-wifi-hotspot`, …) as package dependencies.

From a GitHub Release package:

```bash
sudo pacman -U lanwifi-*-x86_64.pkg.tar.zst
```

### AppImage (any modern Linux)

```bash
chmod +x lanwifi-*-x86_64.AppImage
sudo ./lanwifi-*-x86_64.AppImage
```

Runtime tools (`hostapd`, `dnsmasq`, `iw`, `create_ap`, …) must still be installed on the host.

### Tarball

```bash
tar -xzf lanwifi-*-unknown-linux-gnu.tar.gz
cd lanwifi-*
sudo ./lanwifi
```

### Fedora / RHEL (`.rpm`)

```bash
sudo rpm -i lanwifi-*.x86_64.rpm
```

Install `hostapd`, `dnsmasq`, `iw`, and a `create_ap` equivalent yourself.

## Run from this repo

```bash
cargo build --release
./run.sh
```

`run.sh` rebuilds if needed and re-runs with `sudo`. Packaged installs store config in `~/.config/lanwifi/config.toml`.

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

To build local packages (needs `curl` plus network for `nfpm` / `appimagetool`):

```bash
cargo build --release
./packaging/build-linux.sh
ls dist/
```

## Releases

Push a version tag to publish packages with GitHub Actions:

```bash
git tag v0.1.0
git push origin v0.1.0
```

Assets attached to the release:

- `.deb` — Ubuntu / Debian
- `.pkg.tar.zst` — Arch Linux
- `.rpm` — Fedora / RHEL
- `.AppImage` — generic Linux
- `.tar.gz` — portable binary

## License

MIT
