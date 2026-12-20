use std::{fs, path::Path};

use finalhope_core::{
    BluetoothState, Core, IdentityProblem, InternetState, LanState, Session,
    console::{self, Output},
};
use finalhope_identity::{IdentityError, KeyProtector, KeyStore};
use tempfile::tempdir;

/// Test only: reversible, and gives no protection at all.
struct FakeProtector;

impl KeyProtector for FakeProtector {
    fn protect(&self, secret: &[u8]) -> Result<Vec<u8>, IdentityError> {
        let mut sealed = b"TEST".to_vec();
        sealed.extend(secret.iter().map(|b| b ^ 0x5a));
        Ok(sealed)
    }
    fn unprotect(&self, sealed: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>, IdentityError> {
        let body = sealed
            .strip_prefix(b"TEST")
            .ok_or(IdentityError::Protection)?;
        Ok(zeroize::Zeroizing::new(
            body.iter().map(|b| b ^ 0x5a).collect(),
        ))
    }
}

fn open(path: &Path) -> Core {
    Core::open(path, Box::new(FakeProtector)).unwrap()
}

fn short_code(core: &Core) -> String {
    match core.session() {
        Session::Ready { profile } => profile.short_code.clone(),
        other => panic!("not ready: {other:?}"),
    }
}

#[test]
fn profile_and_settings_survive_a_restart_and_rename_keeps_the_identity() {
    let directory = tempdir().unwrap();
    let mut core = open(directory.path());
    assert_eq!(core.session(), &Session::NeedsProfile);
    assert!(!core.reduced_motion().unwrap());
    core.create_profile("Pibu").unwrap();
    core.set_reduced_motion(true).unwrap();
    let code = short_code(&core);
    core.rename("New_Name").unwrap();
    drop(core);

    let core = open(directory.path());
    assert_eq!(short_code(&core), code);
    assert!(core.reduced_motion().unwrap());
    assert!(matches!(core.session(), Session::Ready { profile } if profile.username == "new_name"));
}

#[test]
fn bad_names_create_nothing_and_a_second_profile_is_refused() {
    let directory = tempdir().unwrap();
    let mut core = open(directory.path());
    assert_eq!(
        core.create_profile("admin").unwrap_err().code(),
        "username_reserved"
    );
    assert_eq!(core.rename("pibu").unwrap_err().code(), "not_ready");
    assert!(!directory.path().join("identity.key").exists());
    core.create_profile("pibu").unwrap();
    assert_eq!(
        core.create_profile("other").unwrap_err().code(),
        "profile_exists"
    );
}

#[test]
fn interrupted_setup_continues_with_the_same_key() {
    let directory = tempdir().unwrap();
    let expected = KeyStore::new(directory.path(), Box::new(FakeProtector))
        .create()
        .unwrap()
        .public_key()
        .short_code();
    let mut core = open(directory.path());
    core.create_profile("pibu").unwrap();
    assert_eq!(short_code(&core), expected);
}

#[test]
fn a_lost_damaged_or_swapped_key_is_reported_and_never_replaced() {
    let directory = tempdir().unwrap();
    let key = directory.path().join("identity.key");
    open(directory.path()).create_profile("pibu").unwrap();

    let expect = |problem| {
        let mut core = open(directory.path());
        assert_eq!(core.session(), &Session::IdentityProblem { problem });
        assert!(core.create_profile("other").is_err());
    };
    fs::write(&key, b"garbage").unwrap();
    expect(IdentityProblem::KeyUnreadable);
    assert_eq!(fs::read(&key).unwrap(), b"garbage");
    fs::remove_file(&key).unwrap();
    expect(IdentityProblem::KeyMissing);
    assert!(!key.exists());
    let store = KeyStore::new(directory.path(), Box::new(FakeProtector));
    store.create().unwrap();
    assert!(matches!(store.create(), Err(IdentityError::AlreadyExists)));
    expect(IdentityProblem::KeyMismatch);
}

#[test]
fn console_runs_only_listed_commands() {
    let directory = tempdir().unwrap();
    let core = open(directory.path());
    for command in [
        "help",
        " STATUS ",
        "version",
        "transports",
        "privacy",
        "peers",
        "routes",
        "queue",
        "diagnostics",
    ] {
        assert!(
            matches!(
                console::run(
                    &core,
                    LanState::Off,
                    BluetoothState::Off,
                    InternetState::Off,
                    &[],
                    command
                ),
                Output::Text(_)
            ),
            "{command}"
        );
    }
    assert_eq!(
        console::run(
            &core,
            LanState::Off,
            BluetoothState::Off,
            InternetState::Off,
            &[],
            "clear"
        ),
        Output::Clear
    );
    let long = "a".repeat(10_000);
    for command in [
        "",
        "dir",
        "help; dir",
        "status | more",
        "help > x",
        "$(help)",
        "`help`",
        "../help",
        "powershell",
        "help && calc",
        "status\nversion",
        &long,
    ] {
        assert!(
            matches!(
                console::run(
                    &core,
                    LanState::Off,
                    BluetoothState::Off,
                    InternetState::Off,
                    &[],
                    command
                ),
                Output::Rejected(_)
            ),
            "{command}"
        );
    }
}
