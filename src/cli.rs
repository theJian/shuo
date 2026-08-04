use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use clap::Parser;

#[derive(Debug, Parser)]
#[command(version, about)]
pub struct Cli {
    /// Text to speak
    #[arg(value_name = "TEXT", conflicts_with = "file")]
    pub text: Option<String>,

    /// Read text from a UTF-8 file
    #[arg(short, long, value_name = "PATH", conflicts_with = "text")]
    pub file: Option<PathBuf>,

    /// Save to a WAV file instead of playing through the speaker
    #[arg(short, long, value_name = "PATH", value_parser = validate_wav_path)]
    pub output: Option<PathBuf>,

    /// MiMo preset voice ID
    #[arg(
        short,
        long,
        default_value = "mimo_default",
        conflicts_with = "voice_design"
    )]
    pub voice: String,

    /// Natural-language instructions for tone, pace, or delivery
    #[arg(short, long, conflicts_with = "voice_design")]
    pub style: Option<String>,

    /// Natural-language description that designs a voice (CN or EN).
    /// Switches to the mimo-v2.5-tts-voicedesign model.
    #[arg(short = 'd', long = "voice-design", value_name = "DESCRIPTION")]
    pub voice_design: Option<String>,
}

impl Cli {
    pub fn read_text(&self, stdin: impl Read, stdin_is_terminal: bool) -> Result<String> {
        let text = match (&self.text, &self.file) {
            (Some(text), None) => text.clone(),
            (None, Some(path)) => fs::read_to_string(path)
                .with_context(|| format!("failed to read {}", path.display()))?,
            (None, None) if !stdin_is_terminal => read_stdin(stdin)?,
            (None, None) => bail!("provide TEXT, --file <PATH>, or pipe text on stdin"),
            (Some(_), Some(_)) => unreachable!("clap prevents conflicting inputs"),
        };

        if text.trim().is_empty() {
            bail!("input text is empty");
        }

        Ok(text)
    }
}

fn read_stdin(mut stdin: impl Read) -> Result<String> {
    let mut text = String::new();
    stdin
        .read_to_string(&mut text)
        .context("failed to read text from stdin")?;
    Ok(text)
}

fn validate_wav_path(value: &str) -> Result<PathBuf, String> {
    let path = Path::new(value);
    let is_wav = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"));

    is_wav
        .then(|| path.to_owned())
        .ok_or_else(|| "output path must have a .wav extension".to_owned())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use clap::Parser;

    use super::Cli;

    #[test]
    fn parses_text_and_defaults() {
        let cli = Cli::try_parse_from(["shuo", "hello"]).unwrap();

        assert_eq!(cli.text.as_deref(), Some("hello"));
        assert_eq!(cli.voice, "mimo_default");
        assert!(cli.output.is_none());
    }

    #[test]
    fn rejects_text_and_file_together() {
        assert!(Cli::try_parse_from(["shuo", "-f", "article.txt", "hello"]).is_err());
    }

    #[test]
    fn rejects_non_wav_output() {
        assert!(Cli::try_parse_from(["shuo", "-o", "out.mp3", "hello"]).is_err());
    }

    #[test]
    fn reads_piped_input() {
        let cli = Cli::try_parse_from(["shuo"]).unwrap();
        let text = cli
            .read_text(Cursor::new("hello from stdin"), false)
            .unwrap();

        assert_eq!(text, "hello from stdin");
    }

    #[test]
    fn rejects_empty_input() {
        let cli = Cli::try_parse_from(["shuo"]).unwrap();

        assert!(cli.read_text(Cursor::new(" \n"), false).is_err());
        assert!(cli.read_text(Cursor::new(""), true).is_err());
    }

    #[test]
    fn parses_voice_design_flag() {
        let cli = Cli::try_parse_from([
            "shuo",
            "-d",
            "warm female voice, mid-30s, calm",
            "good morning",
        ])
        .unwrap();

        assert_eq!(
            cli.voice_design.as_deref(),
            Some("warm female voice, mid-30s, calm")
        );
        assert_eq!(cli.voice, "mimo_default");
    }

    #[test]
    fn rejects_voice_with_voice_design() {
        assert!(
            Cli::try_parse_from(["shuo", "-v", "Chloe", "-d", "warm female voice", "hello"])
                .is_err()
        );
    }

    #[test]
    fn rejects_style_with_voice_design() {
        assert!(
            Cli::try_parse_from(["shuo", "-s", "warm", "-d", "warm female voice", "hello"])
                .is_err()
        );
    }
}
