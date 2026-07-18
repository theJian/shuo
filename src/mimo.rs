use std::time::Duration;

use anyhow::{Context, Result, bail};
use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use reqwest::{Client, StatusCode, header::HeaderValue};
use serde::{Deserialize, Serialize};

use crate::{output::AudioOutput, pcm::Pcm16Decoder};

const ENDPOINT: &str = "https://api.xiaomimimo.com/v1/chat/completions";
const MODEL: &str = "mimo-v2.5-tts";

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
        text: String,
        voice: String,
        style: Option<String>,
        output: &mut dyn AudioOutput,
    ) -> Result<()> {
        let request = SynthesisRequest::new(text, voice, style);
        let response = self
            .client
            .post(&self.endpoint)
            .header("api-key", self.api_key.clone())
            .json(&request)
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

#[derive(Debug, Serialize)]
struct SynthesisRequest {
    model: &'static str,
    messages: Vec<Message>,
    audio: AudioRequest,
    stream: bool,
}

impl SynthesisRequest {
    fn new(text: String, voice: String, style: Option<String>) -> Self {
        let messages = style
            .filter(|style| !style.trim().is_empty())
            .map(|style| Message {
                role: "user",
                content: style,
            })
            .into_iter()
            .chain([Message {
                role: "assistant",
                content: text,
            }])
            .collect();

        Self {
            model: MODEL,
            messages,
            audio: AudioRequest {
                format: "pcm16",
                voice,
            },
            stream: true,
        }
    }
}

#[derive(Debug, Serialize)]
struct Message {
    role: &'static str,
    content: String,
}

#[derive(Debug, Serialize)]
struct AudioRequest {
    format: &'static str,
    voice: String,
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

    use super::{MimoClient, SynthesisRequest, summarize_error};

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
        let request = SynthesisRequest::new(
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
        let request = SynthesisRequest::new(
            "hello".to_owned(),
            "mimo_default".to_owned(),
            Some(" ".into()),
        );
        let value = serde_json::to_value(request).unwrap();

        assert_eq!(value["messages"].as_array().unwrap().len(), 1);
        assert_eq!(value["messages"][0]["role"], "assistant");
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
            .synthesize("hello".to_owned(), "Chloe".to_owned(), None, &mut output)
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
