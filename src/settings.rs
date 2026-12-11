use gpui_kit::{App, Global};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::PathBuf};

mod dialog;
mod paths;
pub(crate) use dialog::{open, open_claude, open_codex, open_service};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Service {
    Prettier,
    TypeScript,
    Eslint,
    Tailwind,
}
impl Service {
    pub const ALL: [Self; 4] = [
        Self::Prettier,
        Self::TypeScript,
        Self::Eslint,
        Self::Tailwind,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Prettier => "Prettier",
            Self::TypeScript => "TypeScript",
            Self::Eslint => "ESLint",
            Self::Tailwind => "Tailwind CSS",
        }
    }
    pub fn command(self) -> &'static str {
        match self {
            Self::Prettier => "prettier",
            Self::TypeScript => "typescript-language-server",
            Self::Eslint => "vscode-eslint-language-server",
            Self::Tailwind => "tailwindcss-language-server",
        }
    }
    pub fn package(self) -> &'static str {
        match self {
            Self::Prettier => "prettier",
            Self::TypeScript => "typescript-language-server",
            Self::Eslint => "vscode-langservers-extracted",
            Self::Tailwind => "@tailwindcss/language-server",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::Prettier => {
                "Format Document uses Prettier and your project's configuration. Formatting is undoable; it does not write files directly."
            }
            Self::TypeScript => {
                "JavaScript and TypeScript completions, hover documentation, and diagnostics. Uses the project's native TypeScript 7 server, or typescript-language-server for older TypeScript versions."
            }
            Self::Eslint => {
                "Live lint diagnostics using your project's ESLint configuration. Install eslint and vscode-langservers-extracted in your project."
            }
            Self::Tailwind => {
                "Class completions, CSS hover previews, and diagnostics. Install tailwindcss and @tailwindcss/language-server in a configured Tailwind project."
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Tool {
    pub enabled: bool,
    pub command: String,
}
impl Default for Tool {
    fn default() -> Self {
        Self {
            enabled: true,
            command: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct CodexConfig {
    pub executable: String,
    pub model: String,
    pub read_only: bool,
}
impl Default for CodexConfig {
    fn default() -> Self {
        Self {
            executable: "codex".into(),
            model: String::new(),
            read_only: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ClaudeConfig {
    pub executable: String,
    pub model: String,
    pub read_only: bool,
    /// Use Bedrock / Vertex / Foundry settings inherited from the environment
    /// instead of the Anthropic account Claude Code is signed in to.
    pub cloud_provider: bool,
}
impl Default for ClaudeConfig {
    fn default() -> Self {
        Self {
            executable: "claude".into(),
            model: String::new(),
            read_only: false,
            cloud_provider: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    pub node: String,
    pub typescript_sdk: String,
    pub prettier: Tool,
    pub typescript: Tool,
    pub eslint: Tool,
    pub tailwind: Tool,
    pub codex: CodexConfig,
    pub claude: ClaudeConfig,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            node: "node".into(),
            typescript_sdk: String::new(),
            prettier: Tool::default(),
            typescript: Tool::default(),
            eslint: Tool::default(),
            tailwind: Tool::default(),
            codex: CodexConfig::default(),
            claude: ClaudeConfig::default(),
        }
    }
}
impl Config {
    pub fn tool(&self, service: Service) -> &Tool {
        match service {
            Service::Prettier => &self.prettier,
            Service::TypeScript => &self.typescript,
            Service::Eslint => &self.eslint,
            Service::Tailwind => &self.tailwind,
        }
    }
    pub fn tool_mut(&mut self, service: Service) -> &mut Tool {
        match service {
            Service::Prettier => &mut self.prettier,
            Service::TypeScript => &mut self.typescript,
            Service::Eslint => &mut self.eslint,
            Service::Tailwind => &mut self.tailwind,
        }
    }
    fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.codex.executable.trim().is_empty(),
            "Enter the Codex executable."
        );
        anyhow::ensure!(
            !self.claude.executable.trim().is_empty(),
            "Enter the Claude executable."
        );
        anyhow::ensure!(
            !self.node.trim().is_empty(),
            "Enter the Node.js executable."
        );
        for value in [
            &self.node,
            &self.typescript_sdk,
            &self.codex.executable,
            &self.codex.model,
            &self.claude.executable,
            &self.claude.model,
        ]
        .into_iter()
        .chain(Service::ALL.iter().map(|s| &self.tool(*s).command))
        {
            anyhow::ensure!(
                !value.contains(['\0', '\n', '\r']),
                "Executable paths must be a single line."
            );
        }
        Ok(())
    }
}

pub(crate) struct Settings {
    pub config: Config,
    pub path: PathBuf,
    pub error: Option<String>,
    original: Option<String>,
}
impl Global for Settings {}
impl Settings {
    pub fn load(path: PathBuf) -> Self {
        let mut settings = Self {
            config: Config::default(),
            path,
            error: None,
            original: None,
        };
        match fs::read_to_string(&settings.path) {
            Ok(text) => {
                match serde_json::from_str(&text) {
                    Ok(config) => settings.config = config,
                    Err(e) => settings.error = Some(format!("Could not read settings: {e}")),
                }
                settings.original = Some(text);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => settings.error = Some(format!("Could not read settings: {e}")),
        }
        settings
    }
    pub fn save(&mut self, config: Config) -> anyhow::Result<()> {
        config.validate()?;
        anyhow::ensure!(
            self.error.is_none(),
            "Fix the settings file before saving: {}",
            self.path.display()
        );
        let disk = match fs::read_to_string(&self.path) {
            Ok(s) => Some(s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        anyhow::ensure!(
            disk == self.original,
            "Settings changed on disk. Restart the editor to reload them."
        );
        let parent = self
            .path
            .parent()
            .ok_or_else(|| anyhow::anyhow!("Invalid settings path"))?;
        fs::create_dir_all(parent)?;
        let text = serde_json::to_string_pretty(&config)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(text.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(&self.path)?;
        self.original = Some(text);
        self.config = config;
        Ok(())
    }
}
pub(crate) fn init(cx: &mut App) {
    // Keep the existing storage location so the Crab rename preserves user settings.
    if let Some(root) = dirs::config_dir() {
        cx.set_global(Settings::load(root.join("tiny-editor/settings.json")));
    }
    crate::language_services::init(cx);
}
#[cfg(test)]
mod tests;
