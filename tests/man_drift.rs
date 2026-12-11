use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

fn extract_long_flags(section: &str) -> BTreeSet<String> {
    let mut flags = BTreeSet::new();
    for token in section.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
        if token.len() > 2 && token.starts_with("--") && token.as_bytes()[2].is_ascii_alphabetic() {
            flags.insert(token.to_owned());
        }
    }
    flags
}

fn help_options_section(help: &str) -> &str {
    help.split_once("Options:").map_or(help, |(_, rest)| rest)
}

fn man_options_section(man: &str) -> &str {
    let after = man.split_once("# OPTIONS").map_or(man, |(_, rest)| rest);
    after.split_once("\n# ").map_or(after, |(opts, _)| opts)
}

#[test]
fn every_binary_help_matches_its_man_page_flags() {
    let bins: [(&str, &str); 13] = [
        ("lattach", env!("CARGO_BIN_EXE_lattach")),
        ("lcalls", env!("CARGO_BIN_EXE_lcalls")),
        ("lchat", env!("CARGO_BIN_EXE_lchat")),
        ("ldecide", env!("CARGO_BIN_EXE_ldecide")),
        ("lembed", env!("CARGO_BIN_EXE_lembed")),
        ("lflags", env!("CARGO_BIN_EXE_lflags")),
        ("lmeta", env!("CARGO_BIN_EXE_lmeta")),
        ("lmodels", env!("CARGO_BIN_EXE_lmodels")),
        ("lmsg", env!("CARGO_BIN_EXE_lmsg")),
        ("lschema", env!("CARGO_BIN_EXE_lschema")),
        ("ltext", env!("CARGO_BIN_EXE_ltext")),
        ("lthink", env!("CARGO_BIN_EXE_lthink")),
        ("ltools", env!("CARGO_BIN_EXE_ltools")),
    ];

    let man_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("man");
    for (name, exe) in bins {
        let out = Command::new(exe).arg("--help").output().expect("run --help");
        assert!(out.status.success(), "{name} --help failed");
        let help = String::from_utf8(out.stdout).expect("utf-8 --help");
        let man_path = man_dir.join(format!("{name}.1.md"));
        let man = fs::read_to_string(&man_path).unwrap_or_else(|e| panic!("missing {}: {e}", man_path.display()));

        let help_flags = extract_long_flags(help_options_section(&help));
        let man_flags = extract_long_flags(man_options_section(&man));
        assert_eq!(
            help_flags, man_flags,
            "flag drift detected between `{name} --help` and `man/{name}.1.md`"
        );
    }
}
