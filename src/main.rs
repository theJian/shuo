use std::{
    env,
    io::{self, IsTerminal},
};

use anyhow::{Context, Result};
use clap::Parser;
use shuo::{
    cli::Cli,
    mimo::MimoClient,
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
        anyhow::bail!("MIMO_API_KEY is empty");
    }

    let client = MimoClient::new(&api_key)?;
    let mut output: Box<dyn AudioOutput> = match cli.output {
        Some(path) => Box::new(WavOutput::create(path)?),
        None => Box::new(SpeakerOutput::open()?),
    };

    client
        .synthesize(text, cli.voice, cli.style, output.as_mut())
        .await?;
    output.finish()
}
