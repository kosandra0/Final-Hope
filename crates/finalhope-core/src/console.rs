//! The diagnostic console: a fixed list of read-only commands, never a shell.

use serde::Serialize;

use finalhope_domain::DeliveryState;

use crate::{BluetoothState, Core, CoreError, InternetState, LanState, Route, Session, VERSION};

const MAX_INPUT_BYTES: usize = 128;

const HELP: &str = "\
help        Show this list
status      Show the state of this app
peers       Show who is connected now
links       Show the steps of recent connections, without names
routes      Show how messages could reach each contact now
queue       Show how many messages wait, without their content
transports  Show which connections exist in this version
privacy     Show what is shared from this device
diagnostics Show a summary without names, to pass on when you ask for help
diagnostics export  Show that summary, then offer to copy it
version     Show the app version
clear       Clear the console";

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "text", rename_all = "snake_case")]
pub enum Output {
    Text(String),
    Rejected(String),
    Clear,
}

/// A device that is connected now.
pub struct Linked {
    pub id: String,
    pub name: String,
    pub code: String,
    pub route: Route,
    pub carries: bool,
}

pub(crate) fn route_name(route: Route) -> &'static str {
    match route {
        Route::Bluetooth => "BLUETOOTH",
        Route::Internet => "INTERNET",
        Route::Lan => "WI-FI",
    }
}

fn list(lines: impl Iterator<Item = String>, none: &str) -> String {
    let lines: Vec<_> = lines.collect();
    if lines.is_empty() {
        none.into()
    } else {
        lines.join("\n")
    }
}

/// Says only what could be tried now. Nobody knows whether it will work.
fn routes(core: &Core, peers: &[Linked]) -> Result<String, CoreError> {
    let carriers = if core.relay_wanted()? {
        peers.iter().filter(|peer| peer.carries).count()
    } else {
        0
    };
    let contacts = core.conversations()?;
    let lines = contacts
        .iter()
        .filter(|contact| contact.relationship == "added")
        .map(|contact| {
            let how = match peers.iter().find(|peer| peer.id == contact.id) {
                Some(peer) => format!("DIRECT OVER {}", route_name(peer.route)),
                None if carriers > 0 => format!("THROUGH {carriers} CONNECTED CARRIER(S)"),
                None => "NONE, MESSAGES WAIT HERE".into(),
            };
            format!("{:<24}  {how}", contact.username)
        });
    Ok(list(lines, "You have no contacts yet."))
}

fn queue(core: &Core) -> Result<String, CoreError> {
    let (mut waiting, mut moving, mut carried) = (0, 0, 0);
    for state in core.unfinished_states()? {
        match state {
            DeliveryState::Transmitting | DeliveryState::SentToPeer => moving += 1,
            DeliveryState::Relayed => carried += 1,
            _ => waiting += 1,
        }
    }
    Ok(format!(
        "Waiting here:           {waiting}\nSent, not confirmed:    {moving}\nWith a carrier:         {carried}\nCarried here for others: {}",
        core.carried_count()?
    ))
}

pub fn run(
    core: &Core,
    lan: LanState,
    bluetooth: BluetoothState,
    internet: InternetState,
    peers: &[Linked],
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
    let internet = match internet {
        InternetState::Off => "OFF",
        InternetState::Waiting => "ON, NO CONNECTION NOW",
        InternetState::On => "ON",
        InternetState::Failed => "FAILED TO START",
    };
    let relay = if core.relay_wanted().unwrap_or(false) {
        "ON"
    } else {
        "OFF"
    };
    if input.len() > MAX_INPUT_BYTES {
        return Output::Rejected("That command is too long.".into());
    }
    let text = |result: Result<String, CoreError>| match result {
        Ok(text) => Output::Text(text),
        Err(error) => Output::Rejected(format!("Not available: {}", error.code())),
    };
    match input.trim().to_ascii_lowercase().as_str() {
        "peers" => Output::Text(list(
            peers.iter().map(|peer| {
                let carries = if peer.carries { "  CARRIES MESSAGES" } else { "" };
                let route = route_name(peer.route);
                format!("{:<24}  {}  {route}{carries}", peer.name, peer.code)
            }),
            "Nobody is connected now.",
        )),
        "routes" => text(routes(core, peers)),
        "queue" => text(queue(core)),
        "diagnostics" => text(queue(core).map(|queue| {
            let on = |route| peers.iter().filter(|peer| peer.route == route).count();
            format!(
                "FINAL-HOPE {VERSION} on {} {}\nWi-Fi:      {lan}, {} connected\nBluetooth:  {bluetooth}, {} connected\nInternet:   {internet}, {} connected\nCarrying:   {relay}\n{queue}",
                std::env::consts::OS,
                std::env::consts::ARCH,
                on(Route::Lan),
                on(Route::Bluetooth),
                on(Route::Internet),
            )
        })),
        "help" => Output::Text(HELP.into()),
        "version" => Output::Text(format!("FINAL-HOPE {VERSION}")),
        "status" => Output::Text(format!(
            "Core:      READY\nIdentity:  {}\nWi-Fi:     {lan}\nBluetooth: {bluetooth}\nInternet:  {internet}\nCarrying:  {relay}\nConnected: {}",
            match core.session() {
                Session::Ready { .. } => "ACTIVE ON THIS DEVICE",
                Session::NeedsProfile => "NOT CREATED",
                Session::IdentityProblem { .. } => "KEY UNAVAILABLE",
            },
            peers.len()
        )),
        "transports" => Output::Text(format!(
            "Local Wi-Fi:   {lan}\nBluetooth LE:  {bluetooth}\nInternet:      {internet}\nWi-Fi Direct:  NOT BUILT YET"
        )),
        "privacy" => Output::Text(
            "Every connection is off until you turn it on.
While local Wi-Fi is on, this device announces a random number on the local network.
While Bluetooth is on, this device announces itself to devices nearby, without your name.
Devices that connect can see your username, public keys and this device's address.
While carrying messages is on, contacts who pass on your messages see who they are from and for.
Messages are end-to-end encrypted. This encryption has not been independently reviewed.
While the internet connection is on, public servers run by the makers of iroh help devices find each other.
Those servers see your public key, your internet address and when you are connected, but never a message.
A contact, or anyone with your code, who connects over the internet can learn your internet address.
While the internet connection is off, nothing is sent to the internet."
                .into(),
        ),
        "clear" => Output::Clear,
        _ => Output::Rejected("Unknown command. Type help to see the list.".into()),
    }
}
