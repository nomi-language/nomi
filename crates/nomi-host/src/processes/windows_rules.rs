//! What Windows does otherwise with a program, as far as it needs no system.

/// The endings of the files that Windows runs when `PATHEXT` says none.
const ENDINGS: &str = ".com;.exe;.bat;.cmd";

/// Whether a program's name is a path to it.
pub(super) fn is_path(program: &str) -> bool {
    program.contains([':', '\\', '/'])
}

/// The files that a command may be, in the order they are looked for: `name`
/// when it has an ending, and then with each of `pathext`. One without is no
/// command: beside `code.cmd` there is a `code` for the shells of Unix.
pub(super) fn with_endings(name: &str, pathext: &str) -> Vec<String> {
    let endings = match pathext.split(';').any(|x| !x.is_empty()) {
        true => pathext.to_lowercase(),
        false => ENDINGS.to_owned(),
    };
    let last = name.rsplit([':', '\\', '/']).next().unwrap_or_default();
    let whole = last.contains('.').then(|| name.to_owned());
    let endings = endings.split(';').map(|x| x.trim_start_matches('.'));
    let more = endings
        .filter(|x| !x.is_empty())
        .map(|x| format!("{name}.{x}"));
    whole.into_iter().chain(more).collect()
}

/// The code that a program exited with, which Windows counts from 0 and the
/// standard library answers with a sign: `0xC0000005` is an access violation.
pub(super) fn exit_code(code: i32) -> i64 {
    code.cast_unsigned().into()
}

/// Whether a signal can be sent to a program, or to the group it leads. Windows
/// has none that one program sends another, and ends a program at once.
pub(super) fn sends(name: &str, group: bool) -> bool {
    name == "SIGKILL" && !group
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_a_file_that_windows_runs() {
        for (name, pathext, want) in [
            ("code", ".EXE;.Cmd", &["code.exe", "code.cmd"][..]),
            ("code", "exe;;.", &["code.exe"]),
            (
                "code",
                "",
                &["code.com", "code.exe", "code.bat", "code.cmd"],
            ),
            ("cl.exe", ".EXE", &["cl.exe", "cl.exe.exe"]),
            ("python3.11", ".EXE", &["python3.11", "python3.11.exe"]),
            (r"C:\a.b\tool", ".exe", &[r"C:\a.b\tool.exe"]),
            (
                "./a.b/tool.cmd",
                ".exe",
                &["./a.b/tool.cmd", "./a.b/tool.cmd.exe"],
            ),
        ] {
            assert_eq!(with_endings(name, pathext), want, "{name} {pathext}");
        }
    }

    #[test]
    fn a_path_has_a_separator_or_a_drive() {
        for (program, want) in [
            ("git", false),
            ("git.exe", false),
            ("./git", true),
            (r"bin\git", true),
            ("C:git", true),
        ] {
            assert_eq!(is_path(program), want, "{program}");
        }
    }

    #[test]
    fn an_exit_code_has_no_sign() {
        for (code, want) in [
            (0, 0),
            (3, 3),
            (-1, 4_294_967_295),
            (-1_073_741_819, 0xC000_0005),
        ] {
            assert_eq!(exit_code(code), want);
        }
    }

    #[test]
    fn a_kill_of_one_program_is_the_one_signal() {
        assert!(sends("SIGKILL", false));
        assert!(!sends("SIGKILL", true));
        for name in [
            "SIGTERM", "SIGINT", "SIGHUP", "SIGUSR1", "SIGSTOP", "SIGQUIT",
        ] {
            assert!(!sends(name, false), "{name}");
        }
    }
}
