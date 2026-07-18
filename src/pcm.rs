use anyhow::{Result, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD};

#[derive(Default)]
pub struct Pcm16Decoder {
    trailing_byte: Option<u8>,
}

impl Pcm16Decoder {
    pub fn decode(&mut self, encoded: &str) -> Result<Vec<i16>> {
        let decoded = STANDARD
            .decode(encoded)
            .map_err(|error| anyhow::anyhow!("invalid base64 audio data: {error}"))?;
        let mut bytes =
            Vec::with_capacity(decoded.len() + usize::from(self.trailing_byte.is_some()));

        if let Some(byte) = self.trailing_byte.take() {
            bytes.push(byte);
        }
        bytes.extend(decoded);

        if bytes.len() % 2 != 0 {
            self.trailing_byte = bytes.pop();
        }

        Ok(bytes
            .chunks_exact(2)
            .map(|sample| i16::from_le_bytes([sample[0], sample[1]]))
            .collect())
    }

    pub fn finish(self) -> Result<()> {
        if self.trailing_byte.is_some() {
            bail!("audio stream ended in the middle of a PCM16 sample");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    use super::Pcm16Decoder;

    #[test]
    fn preserves_samples_split_across_chunks() {
        let bytes = [0x34, 0x12, 0xfe, 0xff];
        let mut decoder = Pcm16Decoder::default();

        assert!(
            decoder
                .decode(&STANDARD.encode(&bytes[..1]))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            decoder.decode(&STANDARD.encode(&bytes[1..])).unwrap(),
            [0x1234, -2]
        );
        decoder.finish().unwrap();
    }

    #[test]
    fn rejects_truncated_sample() {
        let mut decoder = Pcm16Decoder::default();
        decoder.decode(&STANDARD.encode([1])).unwrap();

        assert!(decoder.finish().is_err());
    }

    #[test]
    fn rejects_invalid_base64() {
        assert!(Pcm16Decoder::default().decode("%%%").is_err());
    }
}
