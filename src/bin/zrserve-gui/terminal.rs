//! The Terminal button: find the terminals on this machine and open one with the selected versions.

use super::extras::{Info, env_script, history_script};
use std::{
    env, fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};
use zrserve::{desktop::CREATE_NO_WINDOW, i18n::tf};

pub struct Terminal {
    pub id: &'static str,
    pub label: &'static str,
    pub exe: PathBuf,
}

/// Also true for the app execution aliases in WindowsApps, which `is_file` rejects.
fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !m.is_dir())
}

fn on_path(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|p| exists(p))
}

fn under(variable: &str, rest: &str) -> Option<PathBuf> {
    env::var_os(variable).map(|v| PathBuf::from(v).join(rest))
}

/// Known terminals that are actually installed. Command Prompt is always first.
pub fn detect(info: &Info) -> Vec<Terminal> {
    let git_bash = [
        Some(info.base.join("bin/git/git-bash.exe")),
        under("ProgramFiles", "Git/git-bash.exe"),
        under("LOCALAPPDATA", "Programs/Git/git-bash.exe"),
        on_path("git.exe").and_then(|git| Some(git.parent()?.parent()?.join("git-bash.exe"))),
    ];
    let candidates: [(&str, &str, Vec<Option<PathBuf>>); 8] = [
        ("cmd", "Command Prompt", vec![under("SystemRoot", "System32/cmd.exe")]),
        (
            "wt",
            "Windows Terminal",
            vec![on_path("wt.exe"), under("LOCALAPPDATA", "Microsoft/WindowsApps/wt.exe")],
        ),
        (
            "powershell",
            "Windows PowerShell",
            vec![under("SystemRoot", "System32/WindowsPowerShell/v1.0/powershell.exe")],
        ),
        (
            "pwsh",
            "PowerShell 7",
            vec![on_path("pwsh.exe"), under("ProgramFiles", "PowerShell/7/pwsh.exe")],
        ),
        ("gitbash", "Git Bash", git_bash.into()),
        ("cmder", "Cmder", vec![Some(info.base.join("bin/cmder/Cmder.exe"))]),
        (
            "wezterm",
            "WezTerm",
            vec![
                on_path("wezterm-gui.exe"),
                under("ProgramFiles", "WezTerm/wezterm-gui.exe"),
            ],
        ),
        (
            "alacritty",
            "Alacritty",
            vec![
                on_path("alacritty.exe"),
                under("ProgramFiles", "Alacritty/alacritty.exe"),
            ],
        ),
    ];
    candidates
        .into_iter()
        .filter_map(|(id, label, paths)| {
            let exe = paths.into_iter().flatten().find(|p| exists(p))?;
            Some(Terminal { id, label, exe })
        })
        .collect()
}

fn windows(path: &Path) -> String {
    path.display().to_string().replace('/', "\\")
}

/// Batch line that starts a program in `root`; it inherits the environment set above it.
fn start_line(id: &str, exe: &Path, root: &Path) -> String {
    // "%" would be expanded inside a batch file
    let quoted = |text: String| format!("\"{}\"", text.replace('%', "%%"));
    let (exe, root) = (quoted(windows(exe)), windows(root));
    match id {
        "gitbash" => format!("@start \"\" {exe} {}\r\n", quoted(format!("--cd={root}"))),
        "cmder" => format!("@start \"\" {exe} /START {}\r\n", quoted(root)),
        _ => format!("@start \"\" /D {} {exe}\r\n", quoted(root)),
    }
}

/// Run a batch file in a new console window. `start` gives the window real input handles;
/// spawning cmd.exe directly from a GUI process leaves it without any, and it exits at once.
pub fn console(dir: &Path, switch: &str, script: &Path) -> Command {
    let mut command = Command::new("cmd");
    command
        .raw_arg(format!(
            "/C start \"\" /D \"{}\" cmd.exe {switch} call \"{}\"",
            windows(dir),
            windows(script)
        ))
        .creation_flags(CREATE_NO_WINDOW);
    command
}

/// `choice` is a detected terminal id or the full path of any other program.
pub fn open(info: &Info, state: &Path, found: &[Terminal], choice: &str) -> Result<(), String> {
    let (id, exe) = match found.iter().find(|t| t.id == choice) {
        Some(terminal) => (terminal.id, terminal.exe.clone()),
        None => ("custom", PathBuf::from(choice)),
    };
    if !exists(&exe) {
        return Err(tf("Not found: {}", &[&exe.display().to_string()]));
    }
    fs::create_dir_all(state).map_err(|e| e.to_string())?;
    let file = state.join("env.cmd");
    // cmd and Windows Terminal run the script themselves; Windows Terminal would otherwise
    // reload the environment from the registry and drop ours
    let interactive = matches!(id, "cmd" | "wt");
    let script = env_script(info)
        + &if interactive {
            history_script(info)
        } else {
            start_line(id, &exe, &info.root)
        };
    fs::write(&file, script).map_err(|e| e.to_string())?;
    let file = windows(&file);
    let mut command = match id {
        "cmd" => console(&info.root, "/K", &state.join("env.cmd")),
        "wt" => {
            let mut c = Command::new(&exe);
            c.arg("-d").arg(windows(&info.root)).args(["cmd", "/K", "call", &file]);
            c
        }
        _ => {
            let mut c = Command::new("cmd");
            c.args(["/C", "call", &file]).creation_flags(CREATE_NO_WINDOW);
            c
        }
    };
    command
        .current_dir(&info.root)
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_prompt_is_found_and_start_lines_are_quoted() {
        assert_eq!(detect(&Info::default())[0].id, "cmd");
        let line = start_line("custom", Path::new("C:/My Apps/t.exe"), Path::new("D:/a & 100%"));
        assert_eq!(line, "@start \"\" /D \"D:\\a & 100%%\" \"C:\\My Apps\\t.exe\"\r\n");
        assert!(start_line("gitbash", Path::new("g.exe"), Path::new("D:/www")).contains("\"--cd=D:\\www\""));
    }
}
