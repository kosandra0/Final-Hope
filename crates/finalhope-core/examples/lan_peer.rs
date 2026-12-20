//! Test device without a screen. It accepts everyone and answers each message
//! with "echo: ...", and joins every group it is invited to. Its key is NOT protected: never use it for real messages.
//!
//! lan_peer <folder> <name> <listen: yes|no|here> [address:port] [messages to send]
//!
//! "here" accepts connections from this computer only, so the firewall is not
//! involved. Set FINALHOPE_RELAY=1 to carry messages for contacts.

use std::{
    collections::HashMap,
    net::{Shutdown, TcpListener},
    path::PathBuf,
    sync::Arc,
    thread,
    time::Duration,
};

use finalhope_core::{Node, Route, Session};
use finalhope_identity::{IdentityError, KeyProtector};
use zeroize::Zeroizing;

struct Unprotected;

impl KeyProtector for Unprotected {
    fn protect(&self, secret: &[u8]) -> Result<Vec<u8>, IdentityError> {
        Ok(secret.to_vec())
    }
    fn unprotect(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, IdentityError> {
        Ok(Zeroizing::new(sealed.to_vec()))
    }
}

fn accept_here(node: &Node) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let node = node.clone();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let node = node.clone();
            thread::spawn(move || {
                let writer = stream.try_clone().unwrap();
                let closer = stream.try_clone().unwrap();
                let close = Arc::new(move || {
                    let _ = closer.shutdown(Shutdown::Both);
                });
                node.serve(stream, writer, Route::Lan, false, close, || {});
            });
        }
    });
    port
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let folder = PathBuf::from(&args[0]);
    let node = Node::open(&folder, Box::new(Unprotected), args[2] == "yes", || {}).unwrap();
    if node.snapshot().unwrap().session == Session::NeedsProfile {
        node.create_profile(&args[1]).unwrap();
    }
    let relay = std::env::var_os("FINALHOPE_RELAY").is_some();
    if node.snapshot().unwrap().relay != relay {
        node.set_relay(relay).unwrap();
    }
    if args[2] == "here" {
        println!("HERE {}", accept_here(&node));
    }
    node.set_lan(true).unwrap();
    println!("READY port {:?}", node.lan_port());
    if let Some(address) = args.get(3).filter(|address| address.contains(':')) {
        println!("DIAL {:?}", node.connect_to(address));
    }
    let to_send: usize = args.get(4).and_then(|n| n.parse().ok()).unwrap_or(0);
    let mut answered: HashMap<String, usize> = HashMap::new();
    let mut last = String::new();
    let mut started = false;
    loop {
        let snapshot = node.snapshot().unwrap();
        for person in &snapshot.nearby {
            let known = snapshot.conversations.iter().find(|c| c.id == person.id);
            if known.is_none_or(|c| c.relationship != "added") {
                node.add_contact(&person.id).unwrap();
            }
            if to_send > 0 && !started {
                started = true;
                for n in 0..to_send {
                    node.send_text(&person.id, &format!("message {n}")).unwrap();
                }
            }
        }
        let mut status = format!("LINKS {}", snapshot.nearby.len());
        for contact in &snapshot.conversations {
            let messages = node.messages(&contact.id).unwrap();
            let received: Vec<_> = messages.iter().filter(|m| !m.outgoing).collect();
            let sent = messages.iter().filter(|m| m.outgoing).count();
            let confirmed = messages
                .iter()
                .filter(|m| m.outgoing && m.state == "delivered")
                .count();
            let done = answered.entry(contact.id.clone()).or_insert(sent);
            for message in received.iter().skip(*done) {
                if !message.text.starts_with("echo: ") && to_send == 0 {
                    let _ = node.send_text(&contact.id, &format!("echo: {}", message.text));
                }
                *done += 1;
            }
            status += &format!(
                " | {} {} received {} sent {sent} confirmed {confirmed}",
                contact.username,
                contact.short_code,
                received.len()
            );
        }
        for group in &snapshot.groups {
            if group.status == "invited" {
                node.answer_group(&group.id, true).unwrap();
            }
            let messages = node.group_messages(&group.id).unwrap();
            let received: Vec<_> = messages.iter().filter(|m| !m.outgoing).collect();
            let done = answered.entry(group.id.clone()).or_insert(0);
            for message in received.iter().skip(*done) {
                println!("IN GROUP {}: {}", message.username, message.text);
                if message.text.starts_with("meet") {
                    let _ = node.send_group_text(&group.id, &format!("echo: {}", message.text));
                }
                *done += 1;
            }
            status += &format!(
                " | GROUP {} {} with {}",
                group.name,
                group.status,
                group.members.len()
            );
        }
        if status != last {
            println!("{status}");
            last = status;
        }
        thread::sleep(Duration::from_millis(100));
    }
}
