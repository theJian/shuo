use std::{
    env,
    io::{self, IsTerminal},
};

use anyhow::{Context, Result, bail};
use clap::Parser;
use shuo::{
    cli::Cli,
    mimo::{MimoClient, SynthesizeRequest},
    output::{AudioOutput, SpeakerOutput, WavOutput},
};

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let cli = Cli::parse();
    let stdin = io::stdin();
    let text = cli.read_text(stdin.lock(), stdin.is_terminal())?;
    let api_key = env::var("MIMO_API_KEY").context("MIMO_API_KEY is not set")?;
    if api_key.trim().is_empty() {
        bail!("MIMO_API_KEY is empty");
    }

    let voice_design = cli
        .voice_design
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    if cli.voice_design.is_some() && voice_design.is_none() {
        bail!("--voice-design must not be empty");
    }

    let client = MimoClient::new(&api_key)?;
    let mut output: Box<dyn AudioOutput> = match cli.output {
        Some(path) => Box::new(WavOutput::create(path)?),
        None => Box::new(SpeakerOutput::open()?),
    };

    let request = SynthesizeRequest {
        text,
        voice: voice_design.is_none().then(|| cli.voice.clone()),
        style: voice_design.is_none().then(|| cli.style.clone()).flatten(),
        voice_design,
        audio_format: "pcm16".into(),
    };

    client.synthesize(request, output.as_mut()).await?;
    output.finish()
}
