# Music Studio

Music Studio is one desktop product for writing a song on your own machine. A novice types a description and, if they want singing, lyrics. A professional uses the same song, not a second mode, to edit the plan and the score and to generate again. The model underneath is ACE-Music-V1-Flash (weights released 2026-12-11, Hugging Face `ACE-Music/ACE-Music-V1-Flash`). Performance is the highest product metric: time-to-first-audio and how fast the rest of the song is written. The window is drawn with GPUI. The model never runs inside that window.

This is the product design. It is not an installer, not an inference engine, and not a copy of the upstream web workbench. Upstream already has a Rust service and a page that exposes the same generation loop. Music Studio keeps that loop and replaces the shell: one avant-garde surface, novice to professional by disclosure, interface copy in English and Chinese, inference in another process so playback is not waiting on the UI.

Local inference is the primary path. The hosted site at acemusic.ai is not.

## Workflow

One pipeline serves both people. Nothing in the professional path skips a stage or adds a different model. Empty fields are the novice defaults. Filled fields are the professional overrides.

The language model is given exactly the contract the weights expect:

```
# Caption
{description}

# Lyric
{lyrics, each line stripped of surrounding spaces}
```

The caption is the description: style, instruments, mood, voice. The lyrics are the words to be sung, with section tags such as `[Verse]` and `[Chorus]` when the person writes them. Empty lyrics mean an instrumental. The product does not invent a hum, a scatting voice, or a dummy lyric to fill that box.

### From caption to sound

Five stages run in order. The person can listen as soon as the first audio window exists. Later stages do not wait for the song to finish before that playback starts.

1. **Caption and lyrics.** Required input is the caption. Lyrics are optional. This is the whole novice request.

2. **Plan.** The language model writes a plan before any music: tempo, key, metre, duration, language, and its own restatement of the caption. The language here is the language of the song, which is not the language of the menus. Everything after the plan follows the plan. The product shows the plan as soon as it is written, as one line, for example `96 · A minor · 4/4 · 3:20`.

3. **ABC score, optional and editable.** When a score is requested, the model writes melody and chords in ABC notation and then follows that score. The professional edits this ABC and sends it back. The audio is generated again from the edited score. A song can also be score only, with no audio, when the person wants to fix the notation before spending a render. ABC is the model's control surface. MIDI and MusicXML are exports of that ABC, not a second score the model reads.

4. **Music tokens.** The language model then writes 25 music tokens per second, from a vocabulary of 32,768. Those tokens fix melody, rhythm, voice, and arrangement for the audio that follows. A requested length above 600 seconds is treated as 600 seconds, about 10 minutes, which is the cap. Below that, the model may stop a little early. The song stores the length it actually wrote.

5. **Latent and waveform.** A flow-matching diffusion transformer (DiT 128×25 fps) turns the music tokens, the caption, and the lyrics into a latent of 128 channels at 25 frames per second. A convolutional decoder predicts a spectrum from that latent, and an inverse STFT turns the spectrum into 48 kHz stereo. The DiT does not wait for the last token. As soon as 768 frames of tokens exist (30.72 seconds of the song), it renders the first window and the product plays it. Each later window renders 256 frames again so the sound continues what is already heard, and adds 512 new frames. Listen-while-generating is this windowing, not a separate preview model.

The language model is a 2B Qwen3.5-style network used as a loop: 24 stored layers, the middle 8 run twice per token by default. A small draft model, DSpark, may propose several tokens at once. The language model checks them in one pass and keeps only tokens it would have sampled itself. DSpark is a speed tool on that stage. It is not a different song model, and it is enabled only where it makes that stage faster. See Inference.

### Novice

The first screen asks for a caption and, on a second line the person can open, lyrics. Generate is the only action. Defaults:

- Lyrics empty, so the song is instrumental unless they type words.
- No seed is entered. The service draws one and stores it on the song.
- No bpm, key, or metre override. The plan decides.
- No duration override. The plan decides, still inside the 10 minute cap.
- Score is written as well as audio, so a novice who later wants to edit already has ABC. They do not have to know that on the first run.
- Streaming is on. Playback starts at the first rendered window.

They can stop. Stopping keeps the audio already rendered. They can play that partial song and export it.

### Professional, on the same path

Professional controls write the optional fields of the same request. They do not open a sequencer.

- **Seeds.** A seed is another song for the same caption. The same seed repeats a song only with the same weights, backend, precision, and concurrency. The song record stores all four next to the seed. Changing the backend and expecting the old seed to match is a mistake the UI states in one line when those settings differ.
- **Duration.** A target length in seconds, up to 600. An optional maximum length can only make that shorter.
- **Plan overrides.** bpm, key, and metre replace what the plan would have chosen. Key is spelled the way the model spells it (`A minor`, `B♭ major`, `F# minor`). Metre is the beats per bar (`3`, `4`, `6`). These are sent as overrides, not as hope inside the caption. When a score is supplied, the score's own tempo, key, and metre go into the plan.
- **ABC score edit.** The person changes the ABC and generates audio from that text. The new audio follows the score as edited. Importing an `.abc` file is the same operation.
- **Redo from a bar.** At the play position, redo-from-a-bar keeps the score through that bar and writes the rest of the score and the audio again. The original song stays in the library. The cut is the bar, because the editable object is the score. A time cut on audio that has no bar in view (keep the first N seconds, write the rest again) is the same idea quantized down to one music token, 80 ms. Both produce a new song.

Sampling knobs for the language model (temperature, top-k, top-p, repetition penalty) and DiT knobs (solver, steps, guidance, how much of a window seam is recomputed) exist in the model and stay on their published defaults. They are not on the first screen. A last disclosure, behind the plan overrides, can show them with a reset to those defaults. Shipping a custom recipe as the default would trade the measured song for an unmeasured one, which loses to the performance and quality bar this product is built on.

### Covers

A cover keeps melody and chords and changes the arrangement. The mechanism is the score, not a style-transfer audio encoder.

- A song this product made with a score is covered from that score.
- SheetSage2 is used only when the audio has no score. It transcribes that audio to ABC. The person can read that ABC before generating, because transcription mistakes become the cover. SheetSage2 is not bundled. Its weights are CC BY-NC 4.0 and are a separate install the person chooses. Music Studio never ships those weights and never runs SheetSage2 on a song that already has a score.
- The cover is as long as the source. If the lyrics field is empty, the original lyrics are used. The caption should describe the new style, voice, and instruments, not restate the melody.

### Library and export

The library is local songs on disk. Each entry keeps the caption, the lyrics, the plan, the seed, the backend and precision, the ABC when any exists, and the audio. That is what makes a later edit, cover, or seed repeat possible.

Export writes both:

- **Audio.** The decoder's 48 kHz stereo. Live playback uses the float samples as decoded. A finished export may apply one loudness pass for the file. The formats a person can take away are WAV, FLAC, and MP3.
- **Score.** ABC, because that is what the model wrote, plus MIDI or MusicXML, because that ABC already converts to both. MIDI conversion uses `abc2midi`. MusicXML conversion uses `abc2xml`. Those tools are named on the machine. They are not reimplemented inside the product, and a song with no score exports audio only.

A stopped song exports the audio it has.

### What the person is not offered here

This path is not a multitrack recorder, not a mixer, and not a MIDI sequencer beside the model's score. Plugin hosts (VST, AU) are out. Training or fine-tuning the weights is out. Changing the token rate, the latent shape, or the sample rate is out. Those belong to the weights, and this product does not fork them.

## Interface

One GPUI application. Not a web view of the upstream page, and not a second app for professionals. GPUI (`gpui` and `gpui_platform`, the GPU UI split out of Zed) draws every pixel. Targets are macOS, Windows, and current Linux, as one product and one window.

The first screen is the prompt. A large caption field, a lyrics line that is closed until opened, and Generate. That is the novice path, and it is the only path visible at rest. Professional tools are progressive disclosure on that same surface: the plan line opens the overrides, the score affordance opens the ABC, the playhead offers redo-from-a-bar, the library opens over the same window and closes back to the prompt. Nothing in that list is a dock that is up by default.

The design rejects a traditional multi-panel DAW as the default UI. There is no arrangement timeline, no channel strip, no plugin rack, no mixer, no inspector column, and no transport full of icons. A piano roll may appear inside the score disclosure as one way to edit the same ABC. It is not the home screen, and it is not a place to record MIDI that the model did not ask for.

### What is on screen

At rest the window is mostly empty. Type carries it.

- The caption is the largest text in the window. Placeholder, English: "A song, in one sentence." Chinese: "用一句话写一首歌。"
- Under it, a single control opens lyrics. English label: "Lyrics." Closed hint: "Empty means instrumental." Chinese: "歌词。" and "留空则是器乐。"
- One verb. English: "Generate." Chinese: "生成。" While a song is writing, that verb becomes "Stop." / "停止。" Stop keeps what has been rendered.
- When the plan arrives it is one line under the caption, not a form. Tapping it discloses bpm, key, metre, duration, and seed. English group label: "Plan." Chinese: "计划。"
- When the first window is audible, a single ribbon is the song. It grows as later windows commit. English status, only while generating: "Playing while the rest is written." Chinese: "其余部分还在写，先听这里。" The ribbon is the play control. There is no separate playbar of buttons.
- "Score" / "乐谱" discloses the ABC editor, a staff reading view of that ABC, and the optional note roll. "Redo from this bar" / "从这一小节重写" sits on the bar at the playhead. "Regenerate audio" / "按乐谱重新生成" sends the ABC as it is now.
- "Cover" / "翻唱" is an action on a library song or on an audio file the person brings in. If that audio has no score, the only extra sentence is: "This recording has no score. Transcribe it with SheetSage2. That is a separate install, and it is not bundled." Chinese: "这段录音没有乐谱。用 SheetSage2 转写。它要单独安装，不随本软件提供。"
- "Library" / "曲库" is a stack of songs (title, plan line, length) over the same window. "Export audio and score" / "导出音频和乐谱" offers the audio file and, when a score exists, ABC, MIDI, or MusicXML.

No other chrome. Icons do not substitute for these words. The words are the interface, so the Chinese and English catalogs below are the design, not a later pass.

### How it should look

Avant-garde here means sparse and physical, not a neon imitation of a studio. Near-black ground. One text color. One signal color for the write head on the ribbon, used nowhere else. No knobs, no fake wood, no meters as decoration, no gradients behind the caption. Motion is the plan line appearing and the ribbon advancing. Nothing else moves to show that the app is alive. Reduced motion keeps the same screens and drops the ribbon's travel to a cut.

The window is one column on a laptop and the same column on a wide display. Extra width becomes margin, not a second panel. That is what keeps the professional tools from turning into a DAW when the display gets large.

### Platforms

| OS | Window and drawing | What "current" means |
| --- | --- | --- |
| macOS | Metal, through GPUI | A current macOS that runs the GPUI Metal backend. Apple silicon is also the MLX inference target. Intel Macs can still run the UI. They do not get MLX. |
| Windows | Win32 and DirectX 11, through GPUI | A current 64-bit Windows that runs that backend. |
| Linux | Wayland or X11, wgpu, through `gpui_platform` | A current desktop Linux new enough to run Wayland or X11 with the GPUI build. Both window systems are enabled. The product does not pick a distro. |

GPUI left the Zed tree on 2026-12-09 and is Apache-2.0 and pre-1.0. The three desktops are not equally mature, and that gap will show up during implementation. It is a risk to schedule, not a reason to drop an OS. iOS and the browser build of GPUI are not targets.

### The UI stays off the inference path

The GPUI process owns the window, the catalogs, the library list, and the audio device. It does not import MLX, PyTorch, vLLM, nanovllm, llama.cpp, or ggml, and it does not run the DiT. A song is a job description sent out and a stream of events coming back: plan, score, window ready, done, failed. PCM for each window is written into a ring by the inference process. A small playback thread in the UI process reads that ring. The frame that draws the ribbon only observes how much audio has been committed. If the window stalls, committed audio keeps playing. If inference stalls, the playhead waits at the last committed sample and the window still paints. First audio is the first rendered window, about 30.72 s / 768 frames, and the UI is not allowed to sit in front of that handoff.

## Inference

Performance is the highest metric in the product, above feature surface, above visual density, and above any wish to own the stack. The number that matters first is time-to-first-audio: from Generate until the first 768-frame window is in the playback ring. The number that matters second is generation throughput: how fast the rest of the song is produced against its duration. A 3 minute song that finishes in well under 3 minutes is the shape of success the published engines already demonstrate on fast machines. Music Studio does not claim a faster number than those engines until it has measured one.

The UI process described above is not on this path. Engine choice cannot wait on a frame, a layout, or a catalog lookup.

### Engines by hardware

The engines are the ones documented for ACE-Music-V1-Flash. The product picks from the machine. A person can override the pick. The weights and the input/output contract stay the same across picks.

| Machine | Language model | DiT and convolutional decoder | DSpark |
| --- | --- | --- | --- |
| Apple silicon | MLX | MLX | On. The DSpark drafter ships with this path. |
| NVIDIA | PyTorch, with the language model on vLLM, on Transformers, or on the captured-graph nanovllm runtime | PyTorch | Only where it speeds that stage. vLLM can take the drafter. It is not assumed faster until this machine says so. |
| AMD | PyTorch, with the language model on vLLM, on Transformers, or on nanovllm. On ROCm, nanovllm is the documented fast option for the language model. | PyTorch | Only where it speeds that stage. The nanovllm runtime described for this model runs one sequence and does not use the draft model. |
| Anything else that must still run: Vulkan, or CPU | llama.cpp | ggml, via llama.cpp | Only where it speeds that stage. Drafting the plan and the score often pays. Drafting music tokens often does not, because too few proposals are kept and the extra pass costs more than it saves. The default follows that split, then a measurement on the machine can change it. |

Apple silicon maps to macOS. NVIDIA and AMD appear on Linux and on Windows. Vulkan and CPU cover the rest, including a Mac that is not Apple silicon and a Linux or Windows box with no supported GPU. The C++ path is the portable one, not a second product.

DSpark never changes the song. It proposes tokens. The language model accepts or rejects them. Where a measurement shows the stage slower with the drafter, the drafter stays off for that stage. That is the whole DSpark policy: MLX uses it; every other backend uses it only where it speeds that stage.

Two resident workers match the documented split. One runs the language model. One runs the DiT and the decoder. A coordinator outside the UI owns the token timeline, the 768-frame first window, and the later windows (256 frames rendered again, 512 new). Workers stay loaded across songs so the next Generate does not pay a cold load. Unloading is an explicit act when the person wants the memory back, not something the window does because it lost focus.

### What a later custom engine would have to beat

A custom inference engine is allowed later and is not the plan now. It may replace the backend on a given machine only after it beats the official backend for that machine, on that machine, on both time-to-first-audio and generation throughput. The official set is MLX on Apple silicon, PyTorch with vLLM or nanovllm (Transformers included) on NVIDIA and AMD, and llama.cpp plus ggml elsewhere. Beating a number from a different machine does not count. A custom engine that has not been measured is not described as faster, and it is not the default.

The contract it must keep:

- Input: caption, lyrics (empty means instrumental), optional seed, optional duration up to 600 seconds, optional bpm, key, and metre overrides, optional ABC to follow, and the flag that asks the model to write a score.
- Output stages, unchanged: plan (tempo, key, metre, duration, language), optional ABC, 25 music tokens per second, a flow-matching DiT latent of 128 channels at 25 frames per second, then the convolutional decoder to 48 kHz stereo.
- Streaming, unchanged: first window at 768 frames (30.72 seconds), then windows that repeat 256 frames and add 512.
- Same weights. No fine-tune, no distilled student, no changed vocabulary hidden inside the engine.

An engine that needs a different prompt shape, a different token rate, or a full song before any audio is a different product. It does not ship here.

### Memory and the single GPU

On a machine with one GPU, inference owns the device. GPUI still has to draw. The implementation prefers a drawing path that does not evict the resident workers: the workers stay mapped, and the UI's GPU use stays small enough that the next window is not delayed by a frame. If a platform cannot do that, the measurement of time-to-first-audio decides. A smoother ribbon that costs the first window is a failed trade, because performance outranks the visual.

Published cold sizes are a planning hint, not a promise of this product. Upstream measures roughly 8 GB as the floor for a small GPU build, and on the order of 8 GB for a 4-bit language model plus drafter on Apple silicon before the DiT and decoder. Music Studio shows the chosen backend and precision in the library entry. It does not invent a lower memory mode by quantizing differently from the released weights.

## Languages

The product's own interface copy ships in English and Chinese from the start. Chinese here is Simplified Chinese, locale `zh-Hans`. Song lyrics are not this copy. The model sings whatever language the lyrics are in, and an empty lyric is instrumental in either locale. Menu language and lyric language are different settings and are not tied together.

### Ranking, and what is deferred

"The world's eight most-spoken languages" is taken from one source: Ethnologue 2025 (SIL International), ranked by total speakers, first language plus second language, counting individual languages rather than macrolanguages. The figures below are that edition's totals as tabulated in Wikipedia, "List of languages by total number of speakers," section "Ethnologue (2025)," read 2026-12-12: <https://en.wikipedia.org/wiki/List_of_languages_by_total_number_of_speakers>. A native-speaker ranking would put Mandarin first and would change the membership. This design does not use that ranking.

| Rank | Language | Total speakers (millions) | In this design |
| --- | --- | --- | --- |
| 1 | English | 1,528 | Interface copy is specified below. |
| 2 | Mandarin Chinese | 1,184 | Interface copy is specified below, as Simplified Chinese. |
| 3 | Hindi | 609 | Not translated in this design. |
| 4 | Spanish | 558 | Not translated in this design. |
| 5 | Modern Standard Arabic | 335 | Not translated in this design. |
| 6 | French | 312 | Not translated in this design. |
| 7 | Bengali | 284 | Not translated in this design. |
| 8 | Portuguese | 267 | Not translated in this design. |

English and Chinese are already in that eight. The later phase adds the other six: Hindi, Spanish, Modern Standard Arabic, French, Bengali, and Portuguese. It does not add a ninth through sixteenth, and it does not treat Traditional Chinese, Urdu, or Indonesian as members of this eight. Those six deferred languages have no translated strings in this document. No screen pretends they are done.

### Copy that ships

Strings are the interface. This is the catalog for the surfaces in Interface, not a sample.

| Key | English | Chinese (`zh-Hans`) |
| --- | --- | --- |
| `caption.placeholder` | A song, in one sentence. | 用一句话写一首歌。 |
| `lyrics.label` | Lyrics | 歌词 |
| `lyrics.empty` | Empty means instrumental. | 留空则是器乐。 |
| `generate` | Generate | 生成 |
| `stop` | Stop | 停止 |
| `plan.label` | Plan | 计划 |
| `plan.bpm` | Tempo | 速度 |
| `plan.key` | Key | 调 |
| `plan.metre` | Metre | 拍号 |
| `plan.duration` | Length | 时长 |
| `plan.seed` | Seed | 种子 |
| `playing.partial` | Playing while the rest is written. | 其余部分还在写，先听这里。 |
| `score.label` | Score | 乐谱 |
| `score.redo_bar` | Redo from this bar | 从这一小节重写 |
| `score.regenerate` | Regenerate audio | 按乐谱重新生成 |
| `cover.label` | Cover | 翻唱 |
| `cover.needs_sheetsage` | This recording has no score. Transcribe it with SheetSage2. That is a separate install, and it is not bundled. | 这段录音没有乐谱。用 SheetSage2 转写。它要单独安装，不随本软件提供。 |
| `library.label` | Library | 曲库 |
| `export.label` | Export audio and score | 导出音频和乐谱 |
| `export.audio_only` | This song has no score. Audio only. | 这首没有乐谱，只导出音频。 |
| `seed.mismatch` | This seed matches only the same weights, backend, and precision. | 相同的种子只在相同的权重、后端和精度下得到同一首歌。 |

### Adding a language without rewriting the UI

Every user-visible sentence in the GPUI views is a key lookup into a catalog, one file per locale (`en`, `zh-Hans`, and later `hi`, `es`, `ar`, `fr`, `bn`, `pt`). Views do not concatenate fragments to build a sentence, because word order will not match. Plurals and the seed-mismatch sentence are whole strings per locale, not a noun glued to a shared tail.

Layout does not assume English width. The column wraps. Buttons size to the string. Extra space on a wide window stays margin. The catalog carries a direction. English and Chinese are left to right. Modern Standard Arabic, when it is added, is right to left, and the same column flips from that flag. No view is rewritten to add Hindi, Spanish, Modern Standard Arabic, French, Bengali, or Portuguese. A new locale is a new catalog, a direction, and a font fallback that already covers the script. The six deferred languages are not given catalogs in this design.

Lyric text the person types is passed through to the model as written. It is not passed through the interface catalog and not machine-translated.

## Boundaries

**Upstream.** ACE-Music-V1-Flash's code is Apache-2.0. The weights are under the ACE Music v1 Flash Community License, which is a different document and has to be read before the weights are shipped or offered as a service. This design does not vendor the weights. SheetSage2 stays CC BY-NC 4.0, installed by the person, used only to transcribe audio that has no score.

**Process shape, when this is built.** A GPUI process and an inference process. The inference process may host the documented Python workers or the llama.cpp worker. Music Studio does not re-host generation inside the web UI, and it does not make the cloud API the fallback when a local backend fails. A failure names the missing backend and how to install it.

**Out of this design's implementation.** The GPUI app, installers, the custom engine, translations of Hindi, Spanish, Modern Standard Arabic, French, Bengali, and Portuguese, a DAW, and any change to the weights.

## Sources

Facts about the model follow the 2026-12-11 ACE-Music-V1-Flash repository, not a paraphrase of a generic text-to-music system.

- README, `docs/HOW_IT_WORKS.md`, `docs/PROMPTING.md`, `docs/COVER.md`, `docs/APP.md`, `docs/API.md`, `docs/CLI.md`, `acemusic/backend/README.md`, `docs/ACKNOWLEDGEMENTS.md` in <https://github.com/ACE-Music/ACE-Music-V1-Flash>
- Weights: <https://huggingface.co/ACE-Music/ACE-Music-V1-Flash>
- GPUI as its own Apache-2.0 framework from 2026-12-09: <https://zed.dev/blog/gpui-own-repository>, crates `gpui` and `gpui_platform` (macOS Metal, Windows Win32/DirectX 11, Linux Wayland and X11)
- Speaker totals: Ethnologue 2025, via <https://en.wikipedia.org/wiki/List_of_languages_by_total_number_of_speakers>
