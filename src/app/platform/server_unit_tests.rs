use super::*;

const UNIT_FILE: &str = "# Rex Personal Server\n\
    #   ExecStart=/usr/bin/rex server run --block-dir %h/rex-blocks\n\
    [Unit]\nDescription=Rex Personal Server\n\
    [Service]\nExecStart=/usr/bin/rex server run --log-format text\nRestart=on-failure\n";

fn root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "rex-rune-server-unit-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("lib")).unwrap();
    std::fs::write(root.join("lib").join(UNIT), UNIT_FILE).unwrap();
    root
}

fn dropin(root: &Path, dir: &str, name: &str, text: &str) {
    let dir = root.join(dir).join(format!("{UNIT}.d"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(name), text).unwrap();
}

#[test]
fn keeping_tailscale_on_writes_the_units_own_command_with_its_flags() {
    let root = root("write");
    let place = place_in(&root);
    assert_eq!(place.read(), UnitState::Off);
    place.keep_on("rex-melog").unwrap();
    assert_eq!(
        place.read(),
        UnitState::On {
            name: "rex-melog".into(),
            stale: false,
        }
    );
    let text = std::fs::read_to_string(place.dropin()).unwrap();
    assert!(text.ends_with(
        "[Service]\nExecStart=\nExecStart=/usr/bin/rex server run --log-format text --tailscale --tailscale-hostname rex-melog\n"
    ));
    assert!(
        place.dropin().starts_with(root.join("config")),
        "this account's own directory"
    );

    // A new name replaces the flags rather than adding a second set.
    place.keep_on("rex-desk").unwrap();
    let text = std::fs::read_to_string(place.dropin()).unwrap();
    assert_eq!(text.matches("--tailscale ").count(), 1);
    assert!(text.contains("--tailscale-hostname rex-desk\n"));

    place.stop_keeping().unwrap();
    assert_eq!(place.read(), UnitState::Off);
    assert!(!place.dropin().exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn other_drop_ins_choose_the_command_in_systemds_order() {
    let root = root("order");
    let place = place_in(&root);
    // An install drop-in moves the binary; ours is read last and ignored.
    dropin(
        &root,
        "config",
        "usrlocal.conf",
        "[Service]\nExecStart=\nExecStart=/usr/local/bin/rex server run --log-format text\n",
    );
    dropin(
        &root,
        "config",
        FILE,
        "[Service]\nExecStart=\nExecStart=/old/rex server run --tailscale --tailscale-hostname rex-old\n",
    );
    assert_eq!(
        place.read(),
        UnitState::On {
            name: "rex-old".into(),
            stale: true,
        },
        "a hand-written drop-in is adopted, and it hides the binary usrlocal.conf moved"
    );
    place.keep_on("rex-melog").unwrap();
    let text = std::fs::read_to_string(place.dropin()).unwrap();
    assert!(text.contains(
        "ExecStart=/usr/local/bin/rex server run --log-format text --tailscale --tailscale-hostname rex-melog\n"
    ));

    assert_eq!(
        place.read(),
        UnitState::On {
            name: "rex-melog".into(),
            stale: false,
        }
    );

    // The binary moves again: the drop-in is out of date until it is written again.
    dropin(
        &root,
        "config",
        "usrlocal.conf",
        "[Service]\nExecStart=\nExecStart=/opt/rex/bin/rex server run --log-format text\n",
    );
    assert_eq!(
        place.read(),
        UnitState::On {
            name: "rex-melog".into(),
            stale: true,
        }
    );
    place.keep_on("rex-melog").unwrap();
    assert!(
        std::fs::read_to_string(place.dropin())
            .unwrap()
            .contains("ExecStart=/opt/rex/bin/rex server run --log-format text --tailscale")
    );
    assert_eq!(
        place.read(),
        UnitState::On {
            name: "rex-melog".into(),
            stale: false,
        }
    );

    // A same-named drop-in in a higher-priority directory hides the lower one.
    dropin(
        &root,
        "lib",
        "usrlocal.conf",
        "[Service]\nExecStart=\nExecStart=/lower/rex server run\n",
    );
    place.keep_on("rex-melog").unwrap();
    assert!(
        std::fs::read_to_string(place.dropin())
            .unwrap()
            .contains("ExecStart=/opt/rex/bin/rex server run")
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_drop_in_rex_rune_cannot_read_is_left_alone() {
    let root = root("foreign");
    let place = place_in(&root);
    let other = "[Service]\nEnvironment=EDITOR=nvim\n";
    dropin(&root, "config", FILE, other);
    assert_eq!(place.read(), UnitState::Foreign);
    assert!(place.keep_on("rex-melog").is_err());
    assert!(place.stop_keeping().is_err());
    assert_eq!(
        std::fs::read_to_string(place.dropin()).unwrap(),
        other,
        "untouched"
    );

    // Quoted commands are refused rather than rewritten.
    std::fs::remove_file(place.dropin()).unwrap();
    dropin(
        &root,
        "config",
        "usrlocal.conf",
        "[Service]\nExecStart=\nExecStart=/usr/bin/rex server run --state-dir \"%h/rex state\"\n",
    );
    assert!(place.keep_on("rex-melog").is_err());
    assert!(!place.dropin().exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn without_a_unit_there_is_nothing_to_manage() {
    let root = root("missing");
    std::fs::remove_file(root.join("lib").join(UNIT)).unwrap();
    let place = place_in(&root);
    assert_eq!(place.read(), UnitState::Unavailable);
    assert!(place.keep_on("rex-melog").is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn device_names_are_one_dns_label() {
    for good in ["rex", "rex-melog", "a", &"a".repeat(63)] {
        assert!(valid_name(good), "{good}");
    }
    for bad in [
        "",
        "-rex",
        "rex-",
        "Rex",
        "rex melog",
        "rex.melog",
        &"a".repeat(64),
    ] {
        assert!(!valid_name(bad), "{bad}");
    }
    assert_eq!(default_name("melog"), "rex-melog");
    assert_eq!(default_name("My_Laptop.local"), "rex-my-laptop");
    assert_eq!(default_name(""), "rex");
    assert!(valid_name(&default_name(&"x".repeat(80))));
}
