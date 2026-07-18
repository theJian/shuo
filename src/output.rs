use std::{
    fs::File,
    io::BufWriter,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use hound::{SampleFormat, WavSpec, WavWriter};
use rodio::{OutputStream, OutputStreamBuilder, Sink, buffer::SamplesBuffer};
use tempfile::NamedTempFile;

use crate::{CHANNELS, SAMPLE_RATE};

pub trait AudioOutput {
    fn write(&mut self, samples: &[i16]) -> Result<()>;
    fn finish(self: Box<Self>) -> Result<()>;
}

pub struct SpeakerOutput {
    _stream: OutputStream,
    sink: Sink,
}

impl SpeakerOutput {
    pub fn open() -> Result<Self> {
        let stream = OutputStreamBuilder::open_default_stream()
            .context("failed to open the default audio output device")?;
        let sink = Sink::connect_new(stream.mixer());
        Ok(Self {
            _stream: stream,
            sink,
        })
    }
}

impl AudioOutput for SpeakerOutput {
    fn write(&mut self, samples: &[i16]) -> Result<()> {
        let samples = samples
            .iter()
            .map(|sample| f32::from(*sample) / 32_768.0)
            .collect::<Vec<_>>();
        self.sink
            .append(SamplesBuffer::new(CHANNELS, SAMPLE_RATE, samples));
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<()> {
        self.sink.sleep_until_end();
        Ok(())
    }
}

pub struct WavOutput {
    destination: PathBuf,
    temporary: NamedTempFile,
    writer: Option<WavWriter<BufWriter<File>>>,
}

impl WavOutput {
    pub fn create(destination: impl Into<PathBuf>) -> Result<Self> {
        let destination = destination.into();
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty());
        let temporary = NamedTempFile::new_in(parent.unwrap_or_else(|| Path::new(".")))
            .with_context(|| {
                format!(
                    "failed to create a temporary output beside {}",
                    destination.display()
                )
            })?;
        let file = temporary
            .reopen()
            .context("failed to open the temporary WAV file")?;
        let writer = WavWriter::new(
            BufWriter::new(file),
            WavSpec {
                channels: CHANNELS,
                sample_rate: SAMPLE_RATE,
                bits_per_sample: 16,
                sample_format: SampleFormat::Int,
            },
        )
        .context("failed to initialize WAV output")?;

        Ok(Self {
            destination,
            temporary,
            writer: Some(writer),
        })
    }
}

impl AudioOutput for WavOutput {
    fn write(&mut self, samples: &[i16]) -> Result<()> {
        let writer = self
            .writer
            .as_mut()
            .expect("WAV writer is available until finish");
        for sample in samples {
            writer
                .write_sample(*sample)
                .context("failed to write WAV audio")?;
        }
        Ok(())
    }

    fn finish(mut self: Box<Self>) -> Result<()> {
        self.writer
            .take()
            .expect("WAV writer is finalized once")
            .finalize()
            .context("failed to finalize WAV output")?;
        self.temporary
            .persist(&self.destination)
            .map_err(|error| error.error)
            .with_context(|| format!("failed to save {}", self.destination.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use tempfile::tempdir;

    use super::{AudioOutput, WavOutput};

    #[test]
    fn writes_expected_wav_metadata_and_samples() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("out.wav");
        let mut output: Box<dyn AudioOutput> = Box::new(WavOutput::create(&path).unwrap());
        output.write(&[-32_768, 0, 32_767]).unwrap();
        output.finish().unwrap();

        let mut reader = hound::WavReader::new(File::open(path).unwrap()).unwrap();
        assert_eq!(reader.spec().channels, 1);
        assert_eq!(reader.spec().sample_rate, 24_000);
        assert_eq!(reader.spec().bits_per_sample, 16);
        assert_eq!(
            reader
                .samples::<i16>()
                .collect::<Result<Vec<_>, _>>()
                .unwrap(),
            [-32_768, 0, 32_767]
        );
    }

    #[test]
    fn dropping_failed_output_preserves_existing_file() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("out.wav");
        std::fs::write(&path, b"original").unwrap();

        let mut output = WavOutput::create(&path).unwrap();
        output.write(&[1, 2]).unwrap();
        drop(output);

        assert_eq!(std::fs::read(path).unwrap(), b"original");
    }
}
