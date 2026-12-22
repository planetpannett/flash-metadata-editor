//! Where MKVToolNix (mkvpropedit, mkvmerge, mkvextract) is: the copy that
//! comes with the app, an installed one, or a folder the user picked.
//! MP4 / MOV files don't need it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::settings::{builtin_dir, detect_installed, Settings, ToolsMode};

#[derive(Clone, Debug, PartialEq)]
pub struct Tools {
    pub dir: Option<PathBuf>,
}

fn exe_name(tool: &str) -> String {
    if cfg!(windows) {
        format!("{tool}.exe")
    } else {
        tool.to_string()
    }
}

impl Tools {
    pub fn resolve(s: &Settings) -> Self {
        let dir = match s.tools_mode {
            ToolsMode::BuiltIn => builtin_dir().or_else(detect_installed),
            ToolsMode::Installed => detect_installed(),
            ToolsMode::Custom => {
                let d = PathBuf::from(s.tools_dir.trim());
                (!s.tools_dir.trim().is_empty() && d.join(exe_name("mkvpropedit")).is_file()).then_some(d)
            }
        };
        Tools { dir }
    }

    pub fn found(&self) -> bool {
        self.dir.is_some()
    }

    /// Full path of a tool (or just its name, to be found on PATH).
    pub fn exe(&self, tool: &str) -> String {
        match &self.dir {
            Some(d) => d.join(exe_name(tool)).to_string_lossy().to_string(),
            None => tool.to_string(),
        }
    }

}

/// "104.0" from `mkvpropedit --version` ("mkvpropedit v104.0 ('Chimera') 64-bit").
pub fn version(dir: &Path) -> Option<String> {
    let mut cmd = Command::new(dir.join(exe_name("mkvpropedit")));
    cmd.arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    crate::winutil::no_window(&mut cmd);
    let out = cmd.output().ok()?;
    parse_version(&String::from_utf8_lossy(&out.stdout))
}

pub fn parse_version(text: &str) -> Option<String> {
    let w = text.split_whitespace().find(|w| w.starts_with('v') && w[1..].starts_with(|c: char| c.is_ascii_digit()))?;
    Some(w[1..].to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions() {
        assert_eq!(super::parse_version("mkvpropedit v104.0 ('Chimera') 64-bit\n").as_deref(), Some("104.0"));
        assert_eq!(super::parse_version("nothing"), None);
    }
}
