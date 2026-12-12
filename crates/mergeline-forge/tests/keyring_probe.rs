//! A one-shot check that the system's credential store round-trips on this
//! machine. Not part of the suite: run with `cargo test -p mergeline-forge
//! --test keyring_probe -- --ignored` and it writes and deletes one entry.

#[test]
#[ignore]
fn keychain_round_trips() {
    let entry = keyring::Entry::new("universal-git-desktop", "probe:probe.test").unwrap();
    entry.set_password("{\"token\":\"abc\"}").unwrap();
    let read = entry.get_password().unwrap();
    entry.delete_credential().unwrap();
    assert_eq!(read, "{\"token\":\"abc\"}");
    assert!(entry.get_password().is_err(), "the probe entry is gone");
}
