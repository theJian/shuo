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

Text comes from the `TEXT` argument, `--file`, or stdin — exactly one of them.

The default voice is `mimo_default`. Other preset IDs documented by MiMo include
`冰糖`, `茉莉`, `苏打`, `白桦`, `Mia`, `Chloe`, `Milo`, and `Dean`.

## Options

```sh
shuo [TEXT] [--file PATH] [--output PATH] [--voice VOICE] [--style STYLE] [--voice-design DESCRIPTION]
```

| Flag | Description |
| --- | --- |
| `TEXT` | Text to speak. Conflicts with `--file`. |
| `-f`, `--file <PATH>` | Read text from a UTF-8 file. Conflicts with `TEXT`. |
| `-o`, `--output <PATH>` | Save to a WAV file instead of playing through the speaker. Must end in `.wav`. |
| `-v`, `--voice <VOICE>` | MiMo preset voice ID. Defaults to `mimo_default`. |
| `-s`, `--style <STYLE>` | Natural-language instructions for tone, pace, or delivery. |
| `-d`, `--voice-design <DESCRIPTION>` | Natural-language description that designs a voice (CN or EN). Switches to the `mimo-v2.5-tts-voicedesign` model. Conflicts with `--voice` and `--style`. |
| `-h`, `--help` | Print help. |
| `-V`, `--version` | Print version. |
