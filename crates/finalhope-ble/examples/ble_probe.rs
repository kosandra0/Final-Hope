//! Connects to the first FINAL-HOPE device that advertises nearby and reports
//! how the raw link behaves. Windows only. Sends no identity and no messages.

#[cfg(windows)]
fn main() {
    use std::{
        io::Read,
        sync::{Arc, mpsc},
        time::{Duration, Instant},
    };

    use finalhope_ble::{Radio, Stream, WindowsCentral};

    let began = Instant::now();
    let (found, streams) = mpsc::channel::<Stream>();
    let radio = WindowsCentral.start(Arc::new(move |stream| {
        let _ = found.send(stream);
    }));
    let radio = match radio {
        Ok(radio) => radio,
        Err(problem) => return println!("cannot start: {problem:?}"),
    };
    println!("looking for a device");
    let Ok(mut stream) = streams.recv_timeout(Duration::from_secs(60)) else {
        return println!("nothing found; problem: {:?}", radio.problem());
    };
    println!("{:?} link open", began.elapsed());
    // Looks like the first step of the secure handshake: 32 bytes of key.
    let step = [&[0_u8, 32][..], &[9; 32]].concat();
    println!(
        "{:?} write: {:?}",
        began.elapsed(),
        stream.writer.write_all(&step)
    );
    stream.incoming.patience().set(Duration::from_secs(10));
    let mut buffer = [0; 512];
    let read = stream.incoming.read(&mut buffer);
    println!("{:?} read: {read:?}", began.elapsed());
    (stream.close)();
}

#[cfg(not(windows))]
fn main() {}
