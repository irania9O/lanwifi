use crate::clients::ClientTracker;
use crate::hotspot::HotspotState;
use crate::net::{pick_ap, Iface};
use crate::usage::UsageTracker;

pub fn poll_session(
    usage: &mut UsageTracker,
    clients: &mut ClientTracker,
    status: &HotspotState,
    selected: Option<&Iface>,
    preferred_ap: &str,
) {
    let mut targets = Vec::new();
    if status.running {
        if let Some(share) = &status.share {
            let role = match status.share_kind.as_deref() {
                Some("wifi") => "WiFi",
                Some("tun") => "TUN",
                _ => "LAN",
            };
            targets.push((share.clone(), role.into()));
        }
        if let Some(ap) = &status.ap {
            if targets.iter().all(|(name, _)| name != ap) {
                targets.push((ap.clone(), "AP".into()));
            }
        }
    } else {
        if let Some(sel) = selected {
            targets.push((sel.name.clone(), sel.label().to_string()));
        }
        if let Ok(ap) = pick_ap(preferred_ap) {
            if targets.iter().all(|(name, _)| name != &ap.name) {
                targets.push((ap.name, "AP".into()));
            }
        }
    }
    usage.poll(&targets);
    if status.running {
        clients.poll(status.ap.as_deref(), status.pid);
    } else {
        clients.reset();
    }
}
