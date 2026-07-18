# shuo

`shuo` is a small, streaming text-to-speech CLI for
[Xiaomi MiMo V2.5 TTS](https://mimo.mi.com/docs/zh-CN/quick-start/usage-guide/audio/speech-synthesis-v2.5).
It starts playing audio as MiMo generates it, or saves the same stream as a WAV
file.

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
shuo -o out.wav "hello"            # save a 24 kHz mono WAV
shuo -v Chloe "good morning"       # choose a preset voice
shuo -s "slow and reassuring" "everything is okay"
```

Run `shuo --help` for the full interface.

The default voice is `mimo_default`. Other preset IDs documented by MiMo include
`冰糖`, `茉莉`, `苏打`, `白桦`, `Mia`, `Chloe`, `Milo`, and `Dean`.

## Current scope

- Provider and model: MiMo `mimo-v2.5-tts`
- Playback: default system output device
- File output: WAV only
- Input: one API request per invocation; provider text limits are reported as API
  errors

Voice design, voice cloning, MP3 output, and automatic long-text chunking are not
included in the initial version.

