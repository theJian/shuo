# shuo

`shuo` is a streaming text-to-speech CLI for
[Xiaomi MiMo V2.5 TTS](https://mimo.mi.com/docs/zh-CN/quick-start/usage-guide/audio/speech-synthesis-v2.5).
It plays generated speech or saves it as a WAV file.

## Install

Install a current Rust toolchain, then:

```sh
cargo install --path .
```

On Linux, Rodio's default audio backend may require ALSA development headers:

```sh
sudo apt-get install libasound2-dev
```

Create an API key in the MiMo console and export it:

```sh
export MIMO_API_KEY="your-key"
```

## Use

```sh
shuo "hello"                       # stream to the default speaker
shuo -f article.txt                # speak a UTF-8 file
echo "hello" | shuo                # read stdin
shuo -o out.wav "hello"            # save a WAV file
shuo -v Chloe "good morning"       # choose a preset voice
shuo -s "slow and reassuring" "everything is okay"
shuo -d "warm female voice, mid-30s, calm and measured" "good morning"
shuo -d "deep male voice, mid-40s, slow and deliberate" -o out.wav "hello"
```

Run `shuo --help` for the full interface.

The default voice is `mimo_default`. Other preset IDs documented by MiMo include
`冰糖`, `茉莉`, `苏打`, `白桦`, `Mia`, `Chloe`, `Milo`, and `Dean`.

### Text-designed voice

Pass `-d <DESCRIPTION>` to switch to MiMo's text-designed-voice model
(`mimo-v2.5-tts-voicedesign`). The description should be 1–4 sentences covering
gender/age, timbre, emotion, and pace; role, speaking style, scene, and era
reference are optional. Chinese and English descriptions are both supported.

In this mode:

- `--voice` and `--style` are not allowed.
- The description goes into the API's `user` message; the text to be spoken goes
  into the `assistant` message.
- The request always enables the API's `optimize_text_preview` flag, so MiMo
  may lightly polish the supplied text to better suit the described voice.
- Audio is still streamed as PCM16 and wrapped with a WAV header by `WavOutput`
  when `-o` is set, identical to the preset-voice path.
