//! The profile that `install.sh` adds its directory to, which is that of the
//! shell that SHELL names.

use std::collections::BTreeMap;

use crate::host::Host;
use crate::run::{each_shell, says};

struct Case {
    of: &'static str,
    /// The operating system, as `uname` has it.
    on: &'static str,
    shell: &'static str,
    env: &'static [(&'static str, &'static str)],
    /// The files of the home before, and those that have the line after.
    before: &'static [(&'static str, &'static str)],
    after: &'static [&'static str],
    /// The directory below the home, when it is not the script's own.
    dir: Option<&'static str>,
}

const PLAIN: Case = Case {
    of: "",
    on: "Linux",
    shell: "/bin/zsh",
    env: &[],
    before: &[],
    after: &[".zshrc"],
    dir: None,
};

const CASES: [Case; 9] = [
    Case { of: "zsh", ..PLAIN },
    Case {
        of: "zsh with ZDOTDIR",
        env: &[("ZDOTDIR", "zdot")],
        before: &[("zdot/.zshrc", "setopt autocd\n")],
        after: &["zdot/.zshrc"],
        ..PLAIN
    },
    Case {
        of: "bash on Linux",
        shell: "/bin/bash",
        after: &[".bashrc"],
        ..PLAIN
    },
    Case {
        of: "bash on macOS",
        on: "Darwin",
        shell: "/bin/bash",
        after: &[".bashrc", ".bash_profile"],
        ..PLAIN
    },
    Case {
        of: "bash on macOS with a .profile",
        on: "Darwin",
        shell: "/bin/bash",
        before: &[(".profile", "umask 022\n")],
        after: &[".bashrc", ".profile"],
        ..PLAIN
    },
    Case {
        of: "fish",
        on: "Darwin",
        shell: "/opt/homebrew/bin/fish",
        after: &[".config/fish/conf.d/nomi.fish"],
        ..PLAIN
    },
    Case {
        of: "a shell that it knows no profile of",
        shell: "/bin/ksh",
        after: &[],
        ..PLAIN
    },
    Case {
        of: "NOMI_NO_MODIFY_PATH",
        env: &[("NOMI_NO_MODIFY_PATH", "1")],
        after: &[],
        ..PLAIN
    },
    Case {
        of: "a directory that is named",
        dir: Some("tools/bin"),
        ..PLAIN
    },
];

#[test]
fn the_directory_is_added_to_the_profile_once() {
    each_shell(|own| {
        let host = Host::new();
        let nomi = says("nomi v0.1.0 (a release)");
        host.publish("v0.1.0", "linux_amd64", &[("nomi", &nomi)]);
        host.publish("v0.1.1", "darwin_amd64", &[("nomi", &nomi)]);
        for case in &CASES {
            println!("  {}", case.of);
            let machine = own.another();
            for (name, text) in case.before {
                machine.write(&machine.home.join(name), text);
            }
            let below = case.dir.unwrap_or(".nomi/bin");
            let dir = machine.home.join(below);
            let at = dir.to_str().unwrap();
            let zdot = machine.home.join("zdot");
            let env = case.env.iter().map(|&(name, is)| match name {
                "ZDOTDIR" => (name, zdot.to_str().unwrap()),
                _ => (name, is),
            });
            let mut env: Vec<_> = env.collect();
            env.extend([
                ("SHELL", case.shell),
                ("NOMI_INSTALL_OS", case.on),
                ("NOMI_INSTALL_ARCH", "x86_64"),
            ]);
            env.push(match case.on {
                "Darwin" => ("NOMI_VERSION", "v0.1.1"),
                _ => ("NOMI_VERSION", "v0.1.0"),
            });
            env.extend(case.dir.map(|_| ("NOMI_INSTALL_DIR", at)));

            let line = match case.shell.ends_with("fish") {
                true => format!("\n# nomi\nfish_add_path --path \"$HOME/{below}\"\n"),
                false => format!("\n# nomi\nexport PATH=\"$HOME/{below}:$PATH\"\n"),
            };
            let of = |x: &(&str, &str)| (x.0.to_string(), x.1.to_string());
            let mut want: BTreeMap<String, String> = case.before.iter().map(of).collect();
            for name in case.after {
                *want.entry(name.to_string()).or_default() += &line;
            }
            let ran = machine.install(&host, &[], &env).ends(0);
            assert_eq!(machine.files_but(&dir), want);
            if case.after.is_empty() {
                ran.prints(&format!("{at} is not on your PATH"));
                ran.prints_no("Added ");
                continue;
            }
            let named: Vec<String> = case.after.iter().map(|x| format!("~/{x}")).collect();
            let named = named.join(" and ");
            ran.prints(&format!("Added {at} to PATH in {named}\n"));
            ran.prints("Open a new terminal to have nomi on your PATH");
            ran.prints(&format!(
                "{at}/nomi editor install <editor>    # helix, nvim, vscode or zed\n"
            ));
            machine
                .install(&host, &[], &env)
                .ends(0)
                .prints_no("Added ");
            assert_eq!(machine.files_but(&dir), want);
        }
    });
}
