use std::time::Duration;

use anyhow::{Context, Result, bail};
use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use reqwest::{Client, StatusCode, header::HeaderValue};
use serde::{Deserialize, Serialize};

use crate::{output::AudioOutput, pcm::Pcm16Decoder};

const ENDPOINT: &str = "https://api.xiaomimimo.com/v1/chat/completions";
const MODEL_DEFAULT: &str = "mimo-v2.5-tts";
const MODEL_VOICE_DESIGN: &str = "mimo-v2.5-tts-voicedesign";
const AUDIO_FORMAT_PCM16: &str = "pcm16";
const DEFAULT_VOICE: &str = "mimo_default";

pub struct MimoClient {
    client: Client,
    api_key: HeaderValue,
    endpoint: String,
}

impl MimoClient {
    pub fn new(api_key: &str) -> Result<Self> {
        Self::with_endpoint(api_key, ENDPOINT)
    }

    fn with_endpoint(api_key: &str, endpoint: impl Into<String>) -> Result<Self> {
        let api_key =
            HeaderValue::from_str(api_key).context("MIMO_API_KEY is not a valid header value")?;
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .build()
            .context("failed to initialize the HTTP client")?;

        Ok(Self {
            client,
            api_key,
            endpoint: endpoint.into(),
        })
    }

    pub async fn synthesize(
        &self,
        request: SynthesizeRequest,
        output: &mut dyn AudioOutput,
    ) -> Result<()> {
        let body = match (&request.voice_design, &request.voice) {
            (Some(description), _) => {
                SynthesisRequest::for_voice_design(description.clone(), request.text.clone())
            }
            (None, _) => SynthesisRequest::for_preset(
                request.text.clone(),
                request
                    .voice
                    .clone()
                    .unwrap_or_else(|| DEFAULT_VOICE.to_owned()),
                request.style.clone(),
            ),
        };
        let response = self
            .client
            .post(&self.endpoint)
            .header("api-key", self.api_key.clone())
            .json(&body)
            .send()
            .await
            .context("failed to connect to MiMo")?;

        if response.status() != StatusCode::OK {
            let status = response.status();
            let body = response
                .text()
                .await
                .unwrap_or_else(|_| "<response body unavailable>".to_owned());
            bail!("MiMo API returned {status}: {}", summarize_error(&body));
        }

        let mut events = response.bytes_stream().eventsource();
        let mut decoder = Pcm16Decoder::default();
        let mut received_audio = false;

        while let Some(event) = events.next().await {
            let event = event.context("failed while reading MiMo's audio stream")?;
            if event.data == "[DONE]" {
                break;
            }

            let chunk: StreamChunk = serde_json::from_str(&event.data)
                .context("MiMo returned an invalid stream event")?;
            for audio in chunk
                .choices
                .into_iter()
                .filter_map(|choice| choice.delta.audio)
            {
                let samples = decoder.decode(&audio.data)?;
                if !samples.is_empty() {
                    output.write(&samples)?;
                    received_audio = true;
                }
            }
        }

        decoder.finish()?;
        if !received_audio {
            bail!("MiMo completed without returning audio");
        }
        Ok(())
    }
}

/// Inputs for a synthesis call. Selecting `voice_design` switches the API to
/// the text-designed-voice model; `voice` and `style` are ignored in that mode.
#[derive(Debug)]
pub struct SynthesizeRequest {
    pub text: String,
    pub voice: Option<String>,
    pub style: Option<String>,
    pub voice_design: Option<String>,
    pub audio_format: String,
}

#[derive(Debug, Serialize)]
struct SynthesisRequest {
    model: String,
    messages: Vec<Message>,
    audio: AudioRequest,
    stream: bool,
}

impl SynthesisRequest {
    fn for_preset(text: String, voice: String, style: Option<String>) -> Self {
        let messages = style
            .filter(|style| !style.trim().is_empty())
            .map(|style| Message {
                role: "user".into(),
                content: style,
            })
            .into_iter()
            .chain([Message {
                role: "assistant".into(),
                content: text,
            }])
            .collect();

        Self {
            model: MODEL_DEFAULT.into(),
            messages,
            audio: AudioRequest {
                format: AUDIO_FORMAT_PCM16.into(),
                voice: Some(voice),
                optimize_text_preview: None,
            },
            stream: true,
        }
    }

    fn for_voice_design(description: String, text: String) -> Self {
        let messages = vec![
            Message {
                role: "user".into(),
                content: description,
            },
            Message {
                role: "assistant".into(),
                content: text,
            },
        ];

        Self {
            model: MODEL_VOICE_DESIGN.into(),
            messages,
            audio: AudioRequest {
                format: AUDIO_FORMAT_PCM16.into(),
                voice: None,
                optimize_text_preview: Some(true),
            },
            stream: true,
        }
    }
}

#[derive(Debug, Serialize)]
struct Message {
    role: String,
    content: String,
}

#[derive(Debug, Serialize)]
struct AudioRequest {
    format: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    voice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    optimize_text_preview: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct StreamChunk {
    #[serde(default)]
    choices: Vec<Choice>,
}

#[derive(Debug, Deserialize)]
struct Choice {
    #[serde(default)]
    delta: Delta,
}

#[derive(Debug, Default, Deserialize)]
struct Delta {
    audio: Option<AudioChunk>,
}

#[derive(Debug, Deserialize)]
struct AudioChunk {
    data: String,
}

fn summarize_error(body: &str) -> String {
    const MAX_CHARS: usize = 500;
    let compact = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.chars().count() <= MAX_CHARS {
        compact
    } else {
        format!("{}…", compact.chars().take(MAX_CHARS).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    use anyhow::Result;
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use serde_json::json;

    use crate::output::AudioOutput;

    use super::{MimoClient, SynthesisRequest, SynthesizeRequest, summarize_error};

    #[derive(Default)]
    struct CollectedAudio(Vec<i16>);

    impl AudioOutput for CollectedAudio {
        fn write(&mut self, samples: &[i16]) -> Result<()> {
            self.0.extend_from_slice(samples);
            Ok(())
        }

        fn finish(self: Box<Self>) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn builds_documented_request_shape() {
        let request = SynthesisRequest::for_preset(
            "hello".to_owned(),
            "Chloe".to_owned(),
            Some("bright and quick".to_owned()),
        );

        assert_eq!(
            serde_json::to_value(request).unwrap(),
            json!({
                "model": "mimo-v2.5-tts",
                "messages": [
                    {"role": "user", "content": "bright and quick"},
                    {"role": "assistant", "content": "hello"}
                ],
                "audio": {"format": "pcm16", "voice": "Chloe"},
                "stream": true
            })
        );
    }

    #[test]
    fn omits_blank_style_message() {
        let request = SynthesisRequest::for_preset(
            "hello".to_owned(),
            "mimo_default".to_owned(),
            Some(" ".into()),
        );
        let value = serde_json::to_value(request).unwrap();

        assert_eq!(value["messages"].as_array().unwrap().len(), 1);
        assert_eq!(value["messages"][0]["role"], "assistant");
    }

    #[test]
    fn builds_voicedesign_request_shape() {
        let request = SynthesisRequest::for_voice_design(
            "warm female voice, mid-30s, calm and measured".to_owned(),
            "good morning".to_owned(),
        );

        assert_eq!(
            serde_json::to_value(request).unwrap(),
            json!({
                "model": "mimo-v2.5-tts-voicedesign",
                "messages": [
                    {"role": "user", "content": "warm female voice, mid-30s, calm and measured"},
                    {"role": "assistant", "content": "good morning"}
                ],
                "audio": {"format": "pcm16", "optimize_text_preview": true},
                "stream": true
            })
        );
    }

    #[test]
    fn voicedesign_omits_voice_field() {
        let request = SynthesisRequest::for_voice_design("any description".to_owned(), "hi".into());
        let value = serde_json::to_value(request).unwrap();

        assert!(value["audio"].get("voice").is_none());
    }

    #[test]
    fn voicedesign_sets_optimize_text_preview() {
        let request = SynthesisRequest::for_voice_design("any description".to_owned(), "hi".into());
        let value = serde_json::to_value(request).unwrap();

        assert_eq!(value["audio"]["optimize_text_preview"], json!(true));
    }

    #[test]
    fn preset_omits_optimize_text_preview() {
        let request = SynthesisRequest::for_preset("hello".into(), "Chloe".into(), None);
        let value = serde_json::to_value(request).unwrap();

        assert!(value["audio"].get("optimize_text_preview").is_none());
    }

    #[test]
    fn limits_api_error_length() {
        let summary = summarize_error(&"x".repeat(600));

        assert_eq!(summary.chars().count(), 501);
        assert!(summary.ends_with('…'));
    }

    #[tokio::test]
    async fn sends_authenticated_request_and_decodes_sse_audio() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let encoded = STANDARD.encode([1, 0, 2, 0, 3, 0]);
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let request = read_http_request(&mut socket);
            let event = format!(
                "data: {{\"choices\":[{{\"delta\":{{\"audio\":{{\"data\":\"{encoded}\"}}}}}}]}}\n\n"
            );
            let response_head =
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";

            socket.write_all(response_head.as_bytes()).unwrap();
            let split = event.len() / 2;
            socket.write_all(&event.as_bytes()[..split]).unwrap();
            socket.write_all(&event.as_bytes()[split..]).unwrap();
            socket.write_all(b"data: [DONE]\n\n").unwrap();
            request
        });

        let client =
            MimoClient::with_endpoint("secret", format!("http://{address}/v1/chat/completions"))
                .unwrap();
        let mut output = CollectedAudio::default();
        client
            .synthesize(
                SynthesizeRequest {
                    text: "hello".into(),
                    voice: Some("Chloe".into()),
                    style: None,
                    voice_design: None,
                    audio_format: "pcm16".into(),
                },
                &mut output,
            )
            .await
            .unwrap();
        let request = server.join().unwrap();

        assert_eq!(output.0, [1, 2, 3]);
        assert!(
            request
                .to_ascii_lowercase()
                .contains("\r\napi-key: secret\r\n")
        );
        assert!(request.contains("\"model\":\"mimo-v2.5-tts\""));
        assert!(request.contains("\"role\":\"assistant\""));
    }

    #[tokio::test]
    async fn sends_voicedesign_request_and_decodes_audio() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let encoded = STANDARD.encode([4, 0, 5, 0]);
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let request = read_http_request(&mut socket);
            let event = format!(
                "data: {{\"choices\":[{{\"delta\":{{\"audio\":{{\"data\":\"{encoded}\"}}}}}}]}}\n\n"
            );
            let response_head =
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";

            socket.write_all(response_head.as_bytes()).unwrap();
            socket.write_all(event.as_bytes()).unwrap();
            socket.write_all(b"data: [DONE]\n\n").unwrap();
            request
        });

        let client =
            MimoClient::with_endpoint("secret", format!("http://{address}/v1/chat/completions"))
                .unwrap();
        let mut output = CollectedAudio::default();
        client
            .synthesize(
                SynthesizeRequest {
                    text: "good morning".into(),
                    voice: None,
                    style: None,
                    voice_design: Some("warm female voice, mid-30s, calm".into()),
                    audio_format: "pcm16".into(),
                },
                &mut output,
            )
            .await
            .unwrap();
        let request = server.join().unwrap();

        assert_eq!(output.0, [4, 5]);
        assert!(
            request
                .to_ascii_lowercase()
                .contains("\r\napi-key: secret\r\n")
        );
        assert!(request.contains("\"model\":\"mimo-v2.5-tts-voicedesign\""));
        assert!(!request.contains("\"voice\":"));
    }

    fn read_http_request(socket: &mut impl Read) -> String {
        let mut request = Vec::new();
        let mut buffer = [0; 1024];
        let mut expected_length: Option<usize> = None;

        loop {
            let count = socket.read(&mut buffer).unwrap();
            request.extend_from_slice(&buffer[..count]);
            let Some(header_end) = request.windows(4).position(|bytes| bytes == b"\r\n\r\n") else {
                continue;
            };
            let body_start = header_end + 4;
            let content_length = *expected_length.get_or_insert_with(|| {
                String::from_utf8_lossy(&request[..header_end])
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .and_then(|value| value.parse().ok())
                    })
                    .unwrap()
            });
            if request.len() >= body_start + content_length {
                return String::from_utf8(request).unwrap();
            }
        }
    }
}
