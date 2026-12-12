//! A one-shot check that the store path round-trips through the system's
//! real credential store on this machine. Not part of the suite: run with
//! `cargo test -p mergeline-forge --test store_probe -- --ignored` and it
//! writes and deletes one entry. This catches the credential store silently
//! holding nothing, which the file-backed test store cannot.

use mergeline_core::review::ForgeKind;

#[test]
#[ignore]
fn store_round_trips_in_the_real_keychain() {
    let account = mergeline_forge::Account {
        kind: ForgeKind::Bitbucket,
        host: "probe.example.test".to_string(),
    };
    mergeline_forge::token::store(&account, Some("me"), "abc123").unwrap();
    let found = mergeline_forge::token::available(&account);
    mergeline_forge::token::remove(&account).unwrap();
    assert!(found, "the token written by store() is found again");
    assert!(
        !mergeline_forge::token::available(&account),
        "the probe entry is gone"
    );
}
