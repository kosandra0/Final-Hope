//! The diagnostic console: a fixed list of read-only commands, never a shell.

use serde::Serialize;

use crate::{BluetoothState, Core, LanState, Session, VERSION};

const MAX_INPUT_BYTES: usize = 128;

const HELP: &str = "\
help        Show this list
status      Show the state of this app
version     Show the app version
transports  Show which connections exist in this version
privacy     Show what is shared from this device
clear       Clear the console";

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "text", rename_all = "snake_case")]
pub enum Output {
    Text(String),
    Rejected(String),
    Clear,
}

pub fn run(
    core: &Core,
    lan: LanState,
    bluetooth: BluetoothState,
    links: usize,
    input: &str,
) -> Output {
    let lan = match lan {
        LanState::Off => "OFF",
        LanState::On => "ON",
        LanState::Failed => "FAILED TO START",
    };
    let bluetooth = match bluetooth {
        BluetoothState::Off => "OFF",
        BluetoothState::On => "ON",
        BluetoothState::Unsupported => "NOT SUPPORTED ON THIS DEVICE",
        BluetoothState::TurnedOff => "TURNED OFF IN SYSTEM SETTINGS",
        BluetoothState::NotAllowed => "NOT ALLOWED",
        BluetoothState::Failed => "FAILED TO START",
    };
    let relay = if core.relay_wanted().unwrap_or(false) {
        "ON"
    } else {
        "OFF"
    };
    if input.len() > MAX_INPUT_BYTES {
        return Output::Rejected("That command is too long.".into());
    }
    match input.trim().to_ascii_lowercase().as_str() {
        "help" => Output::Text(HELP.into()),
        "version" => Output::Text(format!("FINAL-HOPE {VERSION}")),
        "status" => Output::Text(format!(
            "Core:      READY\nIdentity:  {}\nWi-Fi:     {lan}\nBluetooth: {bluetooth}\nCarrying:  {relay}\nConnected: {links}",
            match core.session() {
                Session::Ready { .. } => "ACTIVE ON THIS DEVICE",
                Session::NeedsProfile => "NOT CREATED",
                Session::IdentityProblem { .. } => "KEY UNAVAILABLE",
            }
        )),
        "transports" => Output::Text(format!(
            "Local Wi-Fi:   {lan}\nBluetooth LE:  {bluetooth}\nWi-Fi Direct:  NOT BUILT YET"
        )),
        "privacy" => Output::Text(
            "Local Wi-Fi and Bluetooth are off until you turn them on.
While local Wi-Fi is on, this device announces a random number on the local network.
While Bluetooth is on, a phone announces a random number to devices nearby.
Devices that connect can see your username, public keys and this device's address.
While carrying messages is on, contacts who pass on your messages see who they are from and for.
Messages are end-to-end encrypted. This encryption has not been independently reviewed.
Nothing is sent to the internet."
                .into(),
        ),
        "clear" => Output::Clear,
        _ => Output::Rejected("Unknown command. Type help to see the list.".into()),
    }
}
