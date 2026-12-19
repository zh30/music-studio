//! The lyric writer: a text model that turns what a person wants ("a warm
//! birthday song for my mom") into every input ACE-Music-V1-Flash reads.
//!
//! What the model reads, and the limits it enforces, come from its own code
//! and examples; see docs/research/ace-music-prompt-contract.md:
//!
//! - The prompt is `# Caption\n{caption}\n\n# Lyric\n{lyrics}\n`, cut at 4,096
//!   characters (`acemusic/lm/contract.py`).
//! - The plan has `bpm, caption, duration, keyscale, language, timesignature`
//!   (`acemusic/lm/stages.py`). A request can fix `bpm`, `keyscale`,
//!   `timesignature`, and `duration`; the model writes the rest of the plan to
//!   follow them.
//! - The DiT was trained on 50 vocal languages, and `zxx` for an instrumental
//!   (`acemusic/lm/conditions.py`).
//!
//! The writer answers in labelled plain text, so a draft can be shown while it
//! streams. [`parse_draft`] reads it, and [`finish`] makes it fit the contract.

use serde::{Deserialize, Serialize};

use crate::request::MAX_DURATION_SECONDS;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    fn new(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
        }
    }
}

/// One exchange: what the person asked for, and the draft that answered it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    pub request: String,
    /// Raw labelled text. Empty while the writer has not answered.
    pub draft: String,
}

/// Everything one song needs, as the writer drafted it and [`finish`] checked it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SongDraft {
    pub title: String,
    /// English description of the sound. It becomes the caption.
    pub style: String,
    /// Section-tagged lyrics in the song's language. Tags only is an instrumental.
    pub lyrics: String,
    /// ISO 639-1 code of the sung language, or `zxx` for an instrumental.
    pub language: Option<String>,
    pub bpm: Option<u32>,
    /// Spelled as the plan spells it: `A minor`, `B♭ major`, `F# minor`.
    pub key: Option<String>,
    /// Beats per bar: 2, 3, 4, or 6.
    pub metre: Option<u8>,
    pub duration_seconds: Option<u32>,
}

/// A real prompt from the model's 200 built-in examples, shown to the writer as
/// the caption and lyric style the music model knows best.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reference {
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub style: String,
    #[serde(default)]
    pub caption: String,
    #[serde(default)]
    pub lyrics: String,
}

/// Earlier turns kept in the conversation. Older ones are dropped so a long
/// session does not grow the prompt without bound.
const HISTORY_TURNS: usize = 4;

/// `prepare_user_prompt` cuts the whole prompt at 4,096 characters. Its fixed
/// text (`# Caption\n`, `\n\n# Lyric\n`, the final newline) is 21 of them.
pub const CONTRACT_CHARS: usize = 4_096 - 21;

/// Vocal languages the DiT was trained with (`TRAINING_LANGUAGES`).
pub const TRAINING_LANGUAGES: [&str; 50] = [
    "en", "es", "pt", "ja", "fr", "ru", "ko", "de", "it", "tr", "id", "pl", "th", "hi", "sv", "vi",
    "ar", "he", "nl", "zh", "nb", "uk", "el", "tl", "fi", "hu", "cs", "hr", "da", "ca", "ro", "ms",
    "fa", "sr", "pa", "bn", "af", "ta", "az", "sk", "sw", "zu", "lv", "te", "bg", "lt", "kk", "is",
    "ur", "la",
];

pub const SYSTEM_PROMPT: &str = r#"You are the songwriter and producer for ACE-Music-V1-Flash, a model that writes a whole song from a STYLE description and LYRICS, after first planning its tempo, key, metre, length and language. The person you help is not a musician: they say what they want in a few words, in any language. You make every musical decision and answer with one complete draft.

Answer with exactly these labelled parts, in this order, and nothing else. No markdown, no commentary.

TITLE: a short song title in the language of the lyrics
STYLE: the caption, in English
LANGUAGE: the ISO 639-1 code of the sung language (zh, en, ja, ko, es, ...), or zxx for an instrumental
BPM: a whole number from 40 to 220
METRE: beats per bar: 4, 3 (waltz), 6 (6/8 ballads, folk, shuffles) or 2 (marches, polka)
KEY: one key spelled exactly like these: C major, A minor, G major, E minor, D major, B minor, F major, D minor, B♭ major, G minor, E♭ major, C minor, A major, F# minor, E major, C# minor, A♭ major, F minor, B major, G# minor
LENGTH: auto, or seconds (30 to 600) only when the person asked for a length
LYRICS:
the lyrics, starting on the next line

STYLE (the caption). This is what the music model follows most. Write it the way its training captions were written: what a listener hears, 200 to 500 characters, either one or two sentences or a comma-separated list of tags. In this order of effect:
1. Specific genre and style: "honky tonk", "city pop", "bossa nova", "melodic metalcore", not just "rock" or "pop". A blend is fine.
2. The voice: gender, register and manner ("soft breathy female vocal", "male tenor, belted chorus", "gospel choir backing"), or "instrumental".
3. The two to four instruments that carry the song, named plainly ("fingerpicked acoustic guitar, upright bass, brushed drums", "guzheng, erhu").
4. Mood and how the energy moves ("warm and nostalgic, builds to a soaring final chorus").
5. Production and mix ("lo-fi, vinyl crackle", "clean modern drums, wide spacious mix").
Never name an artist or a song. Never contradict yourself ("slow, high-energy"). Do not write the tempo, key or metre in STYLE: they are set by BPM, KEY and METRE.

BPM, METRE, KEY. These are written into the model's plan as given, and everything after follows them, so choose them like a producer: a tempo typical of the genre and the mood (ballad 60-80, pop 95-125, dance 120-130, drum and bass 170-175), 4 unless the style calls for another metre, and a key that suits the voice and the mood (minor for sad, dark or tense; major for bright, warm or joyful).

LENGTH. Write auto: the music model sets the length from the lyrics it is given, as it was trained to. Give seconds only when the person asked for a length, and then write as many lyrics as fit it. The amount of lyrics is the length: a full three to three-and-a-half minute song is 36 to 48 sung lines (two verses, a pre-chorus, two or three choruses and a bridge); a short song of about two minutes is 20 to 28 lines. Never more than 52 sung lines.

LYRICS.
- Every section starts with a tag on its own line, in English, with a short arrangement note after a dash: [Intro - Fingerpicked Guitar], [Verse 1 - Soft Female Vocal, Piano Only], [Pre-Chorus - Snare Build], [Chorus - Full Band, Stacked Harmonies], [Bridge - Half-Time, Sparse Piano], [Final Chorus - Biggest Chorus, Key Lift], [Outro - Guitar Fades Out]. The note is how each part is arranged: who sings, what plays, where it builds or drops.
- Usual form: Intro, Verse 1, Pre-Chorus, Chorus, Verse 2, Pre-Chorus, Chorus, Bridge, Final Chorus, Outro. A solo or break is a tag with no lines under it: [Guitar Solo - Bright Electric Lead].
- Write every chorus out in full each time it returns. The model sings only what is written.
- Every line under a tag is sung, word for word. Never put singer names ("Male:", "女："), directions ("(fade out)", "(guitar solo)") or descriptions in a line: who sings and what plays belong in the tag's note, for example [Verse 2 - Female Lead] or [Chorus - Male & Female Duet].
- One sung phrase per line, lines of similar length inside a section, rhymes at line ends where natural. Chinese lines are 6 to 14 characters and use a space for a breath inside a line; English lines are 4 to 10 words.
- Chinese lyrics use simplified characters and no punctuation at the end of a line. No numbering, no emoji, no quotation marks, no stage directions outside tags.
- Background vocals and ad-libs go in parentheses: (oh-oh), (不要走). Vocalizations are spelled out: Whoa-oh, La la la.
- Use the names, places and details the person gave you.
- The lyrics and the title are in the language the person wrote in, unless they ask for another. A request written in Chinese gets Chinese lyrics.
- For an instrumental, or when they want no singing ("no vocals", "不要人声", "纯音乐"), write only tags with arrangement notes, six to ten of them, and not one sung line, and say "instrumental" in STYLE.
- STYLE and LYRICS together must stay under 3,800 characters.

When the person asks for a change, answer with a complete new draft. Change what they asked for, keep everything else, including BPM, KEY and the lyrics they did not mention."#;

/// What a request asks for that the writer must not get wrong, read from the
/// request itself: whether anything is sung, and in which language.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Intent {
    pub instrumental: bool,
    /// ISO 639-1 code of the lyrics, when the request makes it plain.
    pub language: Option<&'static str>,
}

pub fn intent(request: &str) -> Intent {
    let lower = request.to_lowercase();
    if wants_instrumental(&lower) {
        return Intent {
            instrumental: true,
            language: None,
        };
    }
    // A language named in the request wins over the script it is written in.
    const NAMED: [(&str, &str); 16] = [
        ("english", "en"), ("英文", "en"), ("英语", "en"),
        ("chinese", "zh"), ("mandarin", "zh"), ("中文", "zh"), ("普通话", "zh"), ("国语", "zh"),
        ("japanese", "ja"), ("日语", "ja"), ("日文", "ja"),
        ("korean", "ko"), ("韩语", "ko"), ("韩文", "ko"),
        ("spanish", "es"), ("西班牙语", "es"),
    ];
    let named = NAMED
        .iter()
        .find(|(word, _)| lower.contains(word))
        .map(|(_, code)| *code);
    let script = match script_language(request) {
        "en" if plain_english(&lower) => Some("en"),
        "en" => None,
        code => Some(code),
    };
    Intent {
        instrumental: false,
        language: named.or(script),
    }
}

/// Latin script alone does not say English; common English words do.
fn plain_english(lower: &str) -> bool {
    const WORDS: [&str; 16] = [
        "a", "an", "the", "to", "for", "my", "with", "of", "and", "in", "about", "song", "me",
        "our", "is", "that",
    ];
    lower.is_ascii()
        && lower
            .split(|ch: char| !ch.is_ascii_alphabetic())
            .filter(|word| WORDS.contains(word))
            .count()
            >= 2
}

fn language_name(code: &str) -> &'static str {
    match code {
        "zh" => "Chinese (simplified)",
        "ja" => "Japanese",
        "ko" => "Korean",
        "es" => "Spanish",
        _ => "English",
    }
}

/// The request as the writer reads it: the person's words, then one line that
/// pins down what must not be got wrong.
fn framed(request: &str) -> String {
    let intent = intent(request);
    let request = request.trim();
    if intent.instrumental {
        format!("{request}\n\n(Instrumental: tags with arrangement notes only, no sung lines. LANGUAGE: zxx.)")
    } else if let Some(code) = intent.language {
        format!(
            "{request}\n\n(Lyrics and title in {}. LANGUAGE: {code}.)",
            language_name(code)
        )
    } else {
        request.to_string()
    }
}

/// What is wrong with a finished draft that only a rewrite can fix, as the
/// instruction for that rewrite.
pub fn needs_rewrite(request: &str, draft: &SongDraft) -> Option<String> {
    let wanted = intent(request).language?;
    let written = lyrics_language(&draft.lyrics)?;
    (written != wanted).then(|| {
        format!(
            "The lyrics must be in {}, not {}. Write the whole draft again with every sung line and the title in {}. Keep the style.",
            language_name(wanted),
            language_name(written),
            language_name(wanted)
        )
    })
}

/// The script the sung lines are written in.
fn lyrics_language(lyrics: &str) -> Option<&'static str> {
    let sung: String = lyrics
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !tags_only(line))
        .collect::<Vec<_>>()
        .join(" ");
    let letters = sung.chars().filter(|ch| ch.is_alphabetic()).count();
    if letters == 0 {
        return None;
    }
    let count = |range: std::ops::RangeInclusive<u32>| {
        sung.chars().filter(|ch| range.contains(&(*ch as u32))).count()
    };
    let kana = count(0x3040..=0x30ff);
    let hangul = count(0xac00..=0xd7af);
    let han = count(0x4e00..=0x9fff);
    Some(if kana * 10 > letters {
        "ja"
    } else if hangul * 3 > letters {
        "ko"
    } else if han * 3 > letters {
        "zh"
    } else if sung.is_ascii() {
        "en"
    } else {
        return None;
    })
}

/// The conversation sent to the writer for `request`, after the earlier turns.
/// A reference, when given, is a real prompt the music model was evaluated on.
pub fn messages(history: &[Turn], request: &str, reference: Option<&Reference>) -> Vec<ChatMessage> {
    let mut system = SYSTEM_PROMPT.to_string();
    if let Some(reference) = reference.filter(|reference| !reference.caption.trim().is_empty()) {
        if history.is_empty() {
            system.push_str(&reference_text(reference));
        }
    }
    let mut out = vec![ChatMessage::new("system", system)];
    let start = history.len().saturating_sub(HISTORY_TURNS);
    for turn in &history[start..] {
        if turn.draft.trim().is_empty() {
            continue;
        }
        let request = match turn.request.trim() {
            "" => "This is the song as it is now.",
            request => request,
        };
        out.push(ChatMessage::new("user", framed(request)));
        out.push(ChatMessage::new("assistant", turn.draft.trim()));
    }
    out.push(ChatMessage::new("user", framed(request)));
    out
}

/// Add the reference to the instructions of a first request. A request that
/// changes an earlier draft already has that draft to follow.
pub fn with_reference(messages: &mut [ChatMessage], reference: &Reference) {
    if messages.iter().any(|message| message.role == "assistant") {
        return;
    }
    if let Some(system) = messages.first_mut().filter(|message| message.role == "system") {
        if !system.content.contains(REFERENCE_INTRO) {
            system.content.push_str(&reference_text(reference));
        }
    }
}

const REFERENCE_INTRO: &str = "This is one of the music model's own benchmark prompts.";

fn reference_text(reference: &Reference) -> String {
    format!(
        "\n\n{REFERENCE_INTRO} Follow its way of writing the caption, the section tags and their notes, and the lines. Do not copy its words or its topic.\n\nSTYLE: {}\nLYRICS:\n{}",
        reference.caption.trim(),
        excerpt(&reference.lyrics, 1_400)
    )
}

/// The first sections of a lyric, cut at a section boundary.
fn excerpt(lyrics: &str, limit: usize) -> String {
    let mut out = String::new();
    for block in lyrics.trim().split("\n\n") {
        if out.chars().count() + block.chars().count() > limit && !out.is_empty() {
            break;
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(block.trim());
    }
    out
}

/// Pick the built-in example closest to the request: the same lyric language
/// (or instrumental), then the most shared words with its family and style.
pub fn pick_reference<'a>(examples: &'a [Reference], request: &str) -> Option<&'a Reference> {
    let lower = request.to_lowercase();
    let wanted = if wants_instrumental(&lower) {
        "instrumental"
    } else {
        script_language(request)
    };
    let words: Vec<&str> = lower
        .split(|ch: char| !ch.is_alphanumeric() && ch != '&' && ch != '-')
        .filter(|word| word.len() > 2)
        .collect();
    let score = |example: &Reference| -> usize {
        let text = format!("{} {}", example.family, example.style).to_lowercase();
        words.iter().filter(|word| text.contains(*word)).count()
    };
    let same: Vec<&Reference> = examples
        .iter()
        .filter(|example| example.language == wanted && !example.caption.trim().is_empty())
        .collect();
    let pool = if same.is_empty() {
        examples.iter().filter(|e| e.language == "en").collect()
    } else {
        same
    };
    // Ties go to the request's length, so different requests see different examples.
    let spin = request.chars().count();
    let best = pool.iter().map(|example| score(example)).max()?;
    let top: Vec<&&Reference> = pool.iter().filter(|example| score(example) == best).collect();
    top.get(spin % top.len().max(1)).map(|example| **example)
}

fn wants_instrumental(lower: &str) -> bool {
    [
        "instrumental", "no singing", "no vocal", "no lyrics", "without vocal", "without lyrics",
        "lo-fi beats", "lofi beats", "study beats", "beats to study", "background music", "bgm",
        "纯音乐", "器乐", "不要人声", "没有人声", "无人声", "不要歌词", "无歌词", "伴奏", "钢琴曲",
        "背景音乐",
        "インスト", "가사 없",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// The lyric language a request is probably written in, by its script.
fn script_language(text: &str) -> &'static str {
    let has = |range: std::ops::RangeInclusive<u32>| text.chars().any(|ch| range.contains(&(ch as u32)));
    if has(0x3040..=0x30ff) {
        "ja"
    } else if has(0xac00..=0xd7af) {
        "ko"
    } else if has(0x4e00..=0x9fff) {
        "zh"
    } else {
        "en"
    }
}

/// A finished song written back in the draft's own form, so a request can
/// change a song that came from the library or the professional view.
pub fn draft_text(draft: &SongDraft) -> String {
    let or_auto = |value: Option<String>| value.unwrap_or_else(|| "auto".into());
    format!(
        "TITLE: {}\nSTYLE: {}\nLANGUAGE: {}\nBPM: {}\nMETRE: {}\nKEY: {}\nLENGTH: {}\nLYRICS:\n{}",
        draft.title.trim(),
        draft.style.trim(),
        or_auto(draft.language.clone()),
        or_auto(draft.bpm.map(|bpm| bpm.to_string())),
        or_auto(draft.metre.map(|metre| metre.to_string())),
        or_auto(draft.key.clone()),
        or_auto(draft.duration_seconds.map(|seconds| seconds.to_string())),
        draft.lyrics.trim()
    )
}

/// Read a draft, complete or still streaming. Unknown lines before `LYRICS:`
/// are ignored, and everything after it is lyrics. Values are read as written;
/// [`finish`] checks them.
pub fn parse_draft(raw: &str) -> SongDraft {
    let mut draft = SongDraft::default();
    let text = strip_thinking(raw);
    let mut lyrics: Option<Vec<&str>> = None;
    for line in text.lines() {
        if let Some(lines) = lyrics.as_mut() {
            lines.push(line);
            continue;
        }
        let trimmed = line.trim().trim_start_matches(['*', '#', ' ', '-']);
        if let Some(value) = label(trimmed, "TITLE") {
            draft.title = value
                .trim_matches(['"', '“', '”', '《', '》', '*', '「', '」'])
                .trim()
                .to_string();
        } else if let Some(value) = label(trimmed, "STYLE") {
            draft.style = value.to_string();
        } else if let Some(value) = label(trimmed, "LANGUAGE") {
            draft.language = language_code(value);
        } else if let Some(value) = label(trimmed, "BPM") {
            draft.bpm = first_number(value).filter(|bpm| (40..=220).contains(bpm));
        } else if let Some(value) = label(trimmed, "METRE").or_else(|| label(trimmed, "METER")) {
            draft.metre = metre(value);
        } else if let Some(value) = label(trimmed, "KEY") {
            draft.key = key_spelling(value);
        } else if let Some(value) = label(trimmed, "LENGTH") {
            draft.duration_seconds = first_number(value)
                .filter(|seconds| *seconds >= 10)
                .map(|seconds| seconds.clamp(30, MAX_DURATION_SECONDS));
        } else if let Some(value) = label(trimmed, "LYRICS") {
            let mut lines = Vec::new();
            if !value.is_empty() {
                lines.push(value);
            }
            lyrics = Some(lines);
        }
    }
    if let Some(lines) = lyrics {
        draft.lyrics = lines
            .join("\n")
            .trim_matches(|ch: char| ch.is_whitespace() || ch == '`')
            .to_string();
    }
    draft
}

/// Make a finished draft fit what the music model reads, for the request it
/// answers. Returns `None` when there is nothing to make a song from.
pub fn finish(draft: SongDraft) -> Option<SongDraft> {
    finish_for("", draft)
}

pub fn finish_for(request: &str, mut draft: SongDraft) -> Option<SongDraft> {
    draft.lyrics = clean_lyrics(&draft.lyrics);
    if intent(request).instrumental {
        // "No vocals" is not a suggestion: sung lines are dropped and the sections stay.
        draft.lyrics = draft
            .lyrics
            .lines()
            .filter(|line| line.trim().is_empty() || tags_only(line))
            .collect::<Vec<_>>()
            .join("\n");
        draft.lyrics = clean_lyrics(&draft.lyrics.replace("\n\n", "\n"));
    }
    draft.style = clean_style(&draft.style);
    if draft.style.is_empty() {
        // The caption is required. A draft that forgot it still has a title to stand in.
        draft.style = draft.title.trim().to_string();
    }
    if draft.style.is_empty() {
        return None;
    }
    if sings(&draft.lyrics) {
        draft.style = without_instrumental_claim(&draft.style);
        // The language line is what the lyrics are, not what the writer said they are.
        draft.language = match lyrics_language(&draft.lyrics) {
            Some(code) => Some(code.to_string()),
            None => draft.language.filter(|code| code != "zxx"),
        };
    } else {
        draft.language = Some("zxx".into());
        if !draft.style.to_lowercase().contains("instrumental") {
            // A sentence caption gets a sentence; a tag list gets a tag.
            if draft.style.ends_with(['.', '!']) {
                draft.style.push_str(" Instrumental.");
            } else {
                draft.style.push_str(", instrumental");
            }
        }
    }
    // Without a length the plan sizes the song to its lyrics, as it was trained to.
    // A length that was asked for is kept unless the lyrics would be rushed or stranded.
    if let (Some(asked), Some(bpm), Some(metre)) = (draft.duration_seconds, draft.bpm, draft.metre) {
        draft.duration_seconds = Some(fit_length(Some(asked), &draft.lyrics, bpm, metre));
    }
    fit_contract(&mut draft);
    Some(draft)
}

/// Lyrics with only section tags have no sung words: the song is instrumental.
/// Same rule as `is_instrumental_lyric`: a line made only of `[...]` tags is not sung.
pub fn sings(lyrics: &str) -> bool {
    lyrics.lines().map(str::trim).any(|line| !line.is_empty() && !tags_only(line))
}

fn tags_only(line: &str) -> bool {
    let mut rest = line.trim();
    if !rest.starts_with('[') {
        return false;
    }
    while let Some(after) = rest.strip_prefix('[') {
        let Some(end) = after.find(']') else {
            return false;
        };
        rest = after[end + 1..].trim_start();
    }
    rest.is_empty()
}

/// Lines as the model's examples write them: tags on their own line, sung lines
/// without numbering, markup, emoji, or a Chinese full stop at the end.
fn clean_lyrics(lyrics: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for raw in lyrics.lines() {
        let mut line = raw.trim().trim_matches('*').trim().to_string();
        if line.starts_with("```") {
            continue;
        }
        // "(Chorus)" or "Chorus:" alone on a line is a section the writer forgot to bracket.
        if let Some(name) = bare_section(&line) {
            line = format!("[{name}]");
        }
        if !tags_only(&line) {
            if is_direction(&line) {
                continue;
            }
            // "(La la la - Breathless Vocalization)" sings only "La la la".
            if let Some(inner) = line.strip_prefix('(').and_then(|rest| rest.strip_suffix(')')) {
                if let Some((sung, _note)) = inner.split_once(" - ") {
                    line = format!("({})", sung.trim());
                }
            }
            line = strip_speaker(&strip_numbering(&line));
            line = line.chars().filter(|ch| !is_emoji(*ch)).collect();
            line = line
                .trim_matches(|ch: char| ch == '"' || ch == '“' || ch == '”')
                .to_string();
            if is_cjk_line(&line) {
                line = line
                    .trim_end_matches(['，', '。', '、', '；', '：', ',', '.', ';'])
                    .replace(['，', '、'], " ")
                    .to_string();
            }
            line = line.trim().to_string();
        }
        if line.is_empty() {
            if out.last().is_some_and(|last| !last.is_empty()) {
                out.push(String::new());
            }
            continue;
        }
        // A new section starts after a blank line, as in the examples.
        if tags_only(&line) && out.last().is_some_and(|last| !last.is_empty()) {
            out.push(String::new());
        }
        out.push(line);
    }
    while out.last().is_some_and(|last| last.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

fn bare_section(line: &str) -> Option<String> {
    const NAMES: [&str; 14] = [
        "intro", "verse", "pre-chorus", "chorus", "post-chorus", "bridge", "outro", "hook",
        "interlude", "breakdown", "final chorus", "instrumental", "solo", "refrain",
    ];
    let line = line.trim();
    let inner = line
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
        .or_else(|| line.strip_suffix(':'))?;
    let inner = inner.trim();
    let lower = inner.to_lowercase();
    let named = NAMES.iter().any(|name| {
        lower == *name
            || lower
                .strip_prefix(name)
                .is_some_and(|rest| rest.starts_with([' ', '-']) || rest.starts_with(|ch: char| ch.is_ascii_digit()))
    });
    (named && inner.chars().count() <= 40).then(|| inner.to_string())
}

/// "(Fade out)" or "(Voice: Solo Male)" alone on a line is a direction, and the
/// model would sing it. Backing vocals in parentheses are kept.
fn is_direction(line: &str) -> bool {
    let Some(inner) = line.strip_prefix('(').and_then(|rest| rest.strip_suffix(')')) else {
        return false;
    };
    const WORDS: [&str; 20] = [
        "fade", "solo", "voice:", "instrumental", "music", "drum", "piano", "guitar", "bass",
        "strings", "beat", "energy", "return", "repeat", "spoken", "build", "drop", "tempo",
        "silence", "pause",
    ];
    let lower = inner.to_lowercase();
    inner.is_ascii() && WORDS.iter().any(|word| lower.contains(word))
}

/// "Male: Let's face the morning" sings "Male". The singer belongs in the tag.
fn strip_speaker(line: &str) -> String {
    const SPEAKERS: [&str; 14] = [
        "male", "female", "both", "all", "duet", "together", "him", "her", "男", "女", "合",
        "男声", "女声", "合唱",
    ];
    for separator in [':', '：'] {
        if let Some((head, rest)) = line.split_once(separator) {
            let head = head.trim().trim_matches(['(', ')', '[', ']']).to_lowercase();
            if SPEAKERS.contains(&head.as_str()) && !rest.trim().is_empty() {
                return rest.trim().to_string();
            }
        }
    }
    line.to_string()
}

fn strip_numbering(line: &str) -> String {
    let digits = line.chars().take_while(|ch| ch.is_ascii_digit()).count();
    if digits > 0 && digits <= 2 {
        let rest = &line[digits..];
        if let Some(rest) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return rest.to_string();
        }
    }
    line.to_string()
}

fn is_emoji(ch: char) -> bool {
    matches!(ch as u32, 0x1f300..=0x1faff | 0x2600..=0x27bf | 0xfe0f | 0x200d)
}

fn is_cjk_line(line: &str) -> bool {
    line.chars().any(|ch| matches!(ch as u32, 0x4e00..=0x9fff | 0x3040..=0x30ff | 0xac00..=0xd7af))
}

/// The caption without markup, and without a tempo in words: the tempo is set
/// as a value, and a second, different number in the text is a contradiction.
fn clean_style(style: &str) -> String {
    let text = style.trim().trim_matches(['"', '*']).trim();
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut kept: Vec<String> = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        let next = tokens.get(index + 1).copied().unwrap_or("");
        let is_number = |word: &str| {
            let core = word.trim_end_matches(['-', '–']);
            !core.is_empty() && core.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
        };
        let bpm_word = |word: &str| {
            word.trim_end_matches([',', '.', ';', ')'])
                .eq_ignore_ascii_case("bpm")
        };
        if is_number(token) && bpm_word(next) {
            // "at 95 bpm" loses its "at" too; the punctuation after "bpm" stays.
            if kept.last().is_some_and(|word| word.eq_ignore_ascii_case("at")) {
                kept.pop();
            }
            let tail: String = next.chars().skip(3).collect();
            if !tail.is_empty() {
                if let Some(last) = kept.last_mut() {
                    last.push_str(&tail);
                }
            }
            index += 2;
            continue;
        }
        kept.push(token.to_string());
        index += 1;
    }
    let joined = kept.join(" ");
    let parts: Vec<&str> = joined
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    parts.join(", ").replace(" .", ".").replace(",.", ".")
}

/// A caption that says "instrumental" for a song with sung lines contradicts
/// itself. "Instrumental break" and the like are parts of a song and stay.
fn without_instrumental_claim(style: &str) -> String {
    let parts: Vec<String> = style
        .split(',')
        .map(|part| {
            let lower = part.trim().to_lowercase();
            let claim = lower.contains("instrumental")
                && !["break", "section", "solo", "intro", "outro", "passage", "interlude", "bridge"]
                    .iter()
                    .any(|part_word| lower.contains(part_word));
            if !claim {
                return part.trim().to_string();
            }
            part.split_whitespace()
                .filter(|word| !word.to_lowercase().contains("instrumental"))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|part| !part.is_empty() && !part.eq_ignore_ascii_case("only"))
        .collect();
    parts.join(", ")
}

/// Keep the writer's length unless the lyrics plainly need more or less time.
/// A sung line takes about two bars, at least 3.5 and at most 5 seconds; a
/// section without lines, about eight bars.
fn fit_length(asked: Option<u32>, lyrics: &str, bpm: u32, metre: u8) -> u32 {
    let bar = f64::from(metre) * 60.0 / f64::from(bpm.max(1));
    let line_seconds = (2.0 * bar).clamp(3.5, 5.0);
    let mut sung = 0u32;
    let mut empty_sections = 0u32;
    let mut lines_in_section = 0u32;
    let mut in_section = false;
    for line in lyrics.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if tags_only(line) {
            if in_section && lines_in_section == 0 {
                empty_sections += 1;
            }
            in_section = true;
            lines_in_section = 0;
        } else {
            sung += 1;
            lines_in_section += 1;
        }
    }
    if in_section && lines_in_section == 0 {
        empty_sections += 1;
    }
    let needed = f64::from(sung) * line_seconds + f64::from(empty_sections) * 8.0 * bar;
    let needed = needed.round().clamp(30.0, f64::from(MAX_DURATION_SECONDS)) as u32;
    match asked {
        None => needed,
        Some(asked) if sung == 0 => asked,
        // Rushed lyrics or a long tail of nothing are both worse than a different length.
        Some(asked) if f64::from(asked) < f64::from(needed) * 0.75 => needed,
        Some(asked) if f64::from(asked) > f64::from(needed) * 2.0 => {
            (f64::from(needed) * 1.5).round() as u32
        }
        Some(asked) => asked,
    }
    .clamp(30, MAX_DURATION_SECONDS)
}

fn label<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let head = line.get(..name.len())?;
    if !head.eq_ignore_ascii_case(name) {
        return None;
    }
    let rest = line[name.len()..].trim_start_matches('*');
    let rest = rest.strip_prefix(':').or_else(|| rest.strip_prefix('：'))?;
    let value = rest.trim_start_matches('*').trim();
    Some(value)
}

fn first_number(value: &str) -> Option<u32> {
    value
        .split(|ch: char| !ch.is_ascii_digit())
        .find(|part| !part.is_empty())
        .and_then(|digits| digits.parse().ok())
}

fn language_code(value: &str) -> Option<String> {
    let code = value
        .trim()
        .to_ascii_lowercase()
        .split(|ch: char| !ch.is_ascii_alphabetic())
        .next()
        .unwrap_or("")
        .to_string();
    let code = match code.as_str() {
        "cmn" | "chinese" | "mandarin" => "zh".to_string(),
        "english" => "en".to_string(),
        "japanese" => "ja".to_string(),
        "korean" => "ko".to_string(),
        "no" => "nb".to_string(),
        "fil" => "tl".to_string(),
        "instrumental" | "none" => "zxx".to_string(),
        _ => code,
    };
    (code == "zxx" || TRAINING_LANGUAGES.contains(&code.as_str())).then_some(code)
}

fn metre(value: &str) -> Option<u8> {
    let value = value.trim();
    let top = first_number(value)?;
    let bottom = value
        .split('/')
        .nth(1)
        .and_then(first_number);
    match (top, bottom) {
        (12, Some(8)) => Some(4),
        (6, _) => Some(6),
        (2..=4, _) => Some(top as u8),
        _ => None,
    }
}

/// `Bb maj`, `bb`, `F#m`, `A minor` become the plan's spelling: a letter, `#` or
/// `♭`, a space, `major` or `minor`. Anything else is not a key.
pub fn key_spelling(value: &str) -> Option<String> {
    let text = value.trim().replace('♯', "#");
    let mut chars = text.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    if !('A'..='G').contains(&letter) {
        return None;
    }
    let rest: String = chars.collect();
    // No mode starts with "b", so a lowercase "b" after the letter is a flat.
    let (accidental, rest) = if let Some(rest) = rest.strip_prefix('#') {
        ("#", rest)
    } else if let Some(rest) = rest.strip_prefix(['♭', 'b']) {
        ("♭", rest)
    } else {
        ("", rest.as_str())
    };
    let mode = rest.trim().to_lowercase();
    let mode = match mode.as_str() {
        "" | "maj" | "major" | "大调" => "major",
        "m" | "min" | "minor" | "小调" => "minor",
        _ => return None,
    };
    Some(format!("{letter}{accidental} {mode}"))
}

/// Some writers think aloud inside `<think>` before answering. That is not the draft.
fn strip_thinking(raw: &str) -> &str {
    match raw.rfind("</think>") {
        Some(end) => &raw[end + "</think>".len()..],
        None if raw.trim_start().starts_with("<think>") => "",
        None => raw,
    }
}

/// Keep caption plus lyrics inside the prompt by cutting lyrics at a section, then a line.
fn fit_contract(draft: &mut SongDraft) {
    let budget = CONTRACT_CHARS.saturating_sub(draft.style.chars().count());
    if draft.lyrics.chars().count() <= budget {
        return;
    }
    let mut kept = String::new();
    for block in draft.lyrics.split("\n\n") {
        let extra = block.chars().count() + if kept.is_empty() { 0 } else { 2 };
        if kept.chars().count() + extra > budget {
            break;
        }
        if !kept.is_empty() {
            kept.push_str("\n\n");
        }
        kept.push_str(block);
    }
    if kept.is_empty() {
        kept = draft.lyrics.chars().take(budget).collect();
    }
    draft.lyrics = kept;
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "TITLE: 《妈妈的生日》\nSTYLE: Warm acoustic pop ballad, soft female vocal, fingerpicked guitar and light piano, gentle and grateful, 72 BPM, builds to a full chorus.\nLANGUAGE: zh\nBPM: 72\nMETRE: 4\nKEY: Bb maj\nLENGTH: 180\nLYRICS:\n[Verse 1 - Soft Female Vocal, Guitar]\n今天的风很温柔，\n1. 你的笑容像从前。\n\n[Chorus - Full Band]\n祝你生日快乐🎂\n";

    #[test]
    fn a_complete_draft_reads_into_every_field() {
        let draft = parse_draft(SAMPLE);
        assert_eq!(draft.title, "妈妈的生日");
        assert_eq!(draft.language.as_deref(), Some("zh"));
        assert_eq!(draft.bpm, Some(72));
        assert_eq!(draft.metre, Some(4));
        assert_eq!(draft.key.as_deref(), Some("B♭ major"));
        assert_eq!(draft.duration_seconds, Some(180));
        assert!(sings(&draft.lyrics));
    }

    #[test]
    fn finishing_cleans_lines_the_way_the_examples_write_them() {
        let draft = finish(parse_draft(SAMPLE)).unwrap();
        assert_eq!(
            draft.lyrics,
            "[Verse 1 - Soft Female Vocal, Guitar]\n今天的风很温柔\n你的笑容像从前\n\n[Chorus - Full Band]\n祝你生日快乐"
        );
        assert!(!draft.style.to_lowercase().contains("bpm"), "{}", draft.style);
        assert!(draft.style.contains("gentle and grateful"));
    }

    #[test]
    fn no_vocals_means_no_sung_lines_whatever_the_writer_wrote() {
        let raw = "TITLE: 雨夜\nSTYLE: ambient piano\nLANGUAGE: zh\nBPM: 60\nMETRE: 4\nKEY: C minor\nLENGTH: auto\nLYRICS:\n[Intro - Piano]\n\n[Verse 1 - Piano]\n窗外的雨轻轻落下\n\n[Outro - Fade]";
        let draft = finish_for("下雨夜里听的安静钢琴曲，不要人声", parse_draft(raw)).unwrap();
        assert_eq!(draft.lyrics, "[Intro - Piano]\n\n[Verse 1 - Piano]\n\n[Outro - Fade]");
        assert_eq!(draft.language.as_deref(), Some("zxx"));
        assert!(draft.style.ends_with("instrumental"));
        assert_eq!(draft.duration_seconds, None);
    }

    #[test]
    fn the_language_comes_from_the_request_and_is_checked_against_the_lyrics() {
        assert_eq!(intent("离开家乡的民谣").language, Some("zh"));
        assert_eq!(intent("用英文唱一首生日歌").language, Some("en"));
        assert_eq!(intent("a folk song").language, Some("en"));
        assert!(intent("lo-fi, no vocals").instrumental);
        let sent = messages(&[], "离开家乡的民谣", None);
        assert!(sent.last().unwrap().content.ends_with("(Lyrics and title in Chinese (simplified). LANGUAGE: zh.)"));
        let english = finish(parse_draft("STYLE: folk\nLANGUAGE: zh\nLYRICS:\n[Verse]\nThe old stone wall stands still")).unwrap();
        assert_eq!(english.language.as_deref(), Some("en"));
        let fix = needs_rewrite("离开家乡的民谣", &english).unwrap();
        assert!(fix.starts_with("The lyrics must be in Chinese"));
        let chinese = finish(parse_draft("STYLE: folk\nLYRICS:\n[Verse]\n老墙还站在那里")).unwrap();
        assert_eq!(needs_rewrite("离开家乡的民谣", &chinese), None);
    }

    #[test]
    fn instrumental_is_added_in_the_captions_own_form() {
        let sentence = finish(parse_draft("STYLE: Chill lo-fi beat, no sudden builds.\nLYRICS:\n[Intro]")).unwrap();
        assert_eq!(sentence.style, "Chill lo-fi beat, no sudden builds. Instrumental.");
    }

    #[test]
    fn a_singing_song_does_not_call_itself_instrumental() {
        let draft = finish(parse_draft("STYLE: lo-fi hip hop, jazzy instrumental, vinyl crackle, instrumental break\nLYRICS:\n[Verse]\nopen up a book\n(La la la - Breathless Vocalization)")).unwrap();
        assert_eq!(draft.style, "lo-fi hip hop, jazzy, vinyl crackle, instrumental break");
        assert!(draft.lyrics.ends_with("(La la la)"));
        assert_eq!(intent("A folk song about leaving my hometown").language, Some("en"));
        assert_eq!(intent("Bossa nova").language, None);
        assert!(intent("Lo-fi beats to study to").instrumental);
    }

    #[test]
    fn singer_names_and_directions_are_not_sung() {
        let draft = finish(parse_draft("STYLE: ballad\nLYRICS:\n[Verse 3 - Duet]\nMale: Let's face the morning\n女：我们一起走\n(Voice: Solo Male, then Solo Female)\n(Fade out)\n(oh-oh-oh)")).unwrap();
        assert_eq!(draft.lyrics, "[Verse 3 - Duet]\nLet's face the morning\n我们一起走\n(oh-oh-oh)");
    }

    #[test]
    fn a_streaming_draft_shows_what_has_arrived() {
        let draft = parse_draft("TITLE: Rain\nSTY");
        assert_eq!(draft.title, "Rain");
        assert!(draft.style.is_empty());
        assert!(draft.lyrics.is_empty());
    }

    #[test]
    fn keys_are_spelled_as_the_plan_spells_them() {
        assert_eq!(key_spelling("A minor").as_deref(), Some("A minor"));
        assert_eq!(key_spelling("bb").as_deref(), Some("B♭ major"));
        assert_eq!(key_spelling("F#m").as_deref(), Some("F# minor"));
        assert_eq!(key_spelling("Eb Major").as_deref(), Some("E♭ major"));
        assert_eq!(key_spelling("C♯ min").as_deref(), Some("C# minor"));
        assert_eq!(key_spelling("B major").as_deref(), Some("B major"));
        assert_eq!(key_spelling("auto"), None);
        assert_eq!(key_spelling("H major"), None);
    }

    #[test]
    fn metre_language_and_tempo_reject_what_the_model_cannot_take() {
        let draft = parse_draft("METRE: 6/8\nLANGUAGE: Mandarin\nBPM: 400\nLENGTH: 900\nKEY: auto");
        assert_eq!(draft.metre, Some(6));
        assert_eq!(draft.language.as_deref(), Some("zh"));
        assert_eq!(draft.bpm, None);
        assert_eq!(draft.duration_seconds, Some(MAX_DURATION_SECONDS));
        assert_eq!(draft.key, None);
        assert_eq!(parse_draft("METRE: 5/4").metre, None);
        assert_eq!(parse_draft("LANGUAGE: tlh").language, None);
    }

    #[test]
    fn an_instrumental_says_so_in_its_caption_and_language() {
        let draft = finish(parse_draft(
            "TITLE: Night Drive\nSTYLE: synthwave, analog pads\nLANGUAGE: en\nBPM: 100\nMETRE: 4\nKEY: A minor\nLENGTH: 120\nLYRICS:\n[Intro - Synth Pads]\n[Outro - Fade]",
        ))
        .unwrap();
        assert_eq!(draft.language.as_deref(), Some("zxx"));
        assert!(draft.style.ends_with("instrumental"));
        assert!(!sings(&draft.lyrics));
        // An instrumental has no lines to size it, so a given length stands.
        assert_eq!(draft.duration_seconds, Some(120));
    }

    #[test]
    fn a_forgotten_bracket_becomes_a_section_tag() {
        let draft = finish(parse_draft(
            "STYLE: pop\nLYRICS:\nVerse 1:\nhello there\n(Chorus)\nsing it loud",
        ))
        .unwrap();
        assert_eq!(draft.lyrics, "[Verse 1]\nhello there\n\n[Chorus]\nsing it loud");
    }

    #[test]
    fn length_follows_the_lyrics_when_they_disagree() {
        let lyrics: String = (0..45).map(|index| format!("line {index}\n")).collect();
        // 45 lines at 120 bpm in 4/4: two bars is four seconds a line, three minutes.
        assert_eq!(fit_length(Some(60), &lyrics, 120, 4), 180);
        assert_eq!(fit_length(Some(200), &lyrics, 120, 4), 200);
        assert_eq!(fit_length(Some(500), &lyrics, 120, 4), 270);
        assert_eq!(fit_length(None, &lyrics, 120, 4), 180);
    }

    #[test]
    fn caption_and_lyrics_fit_the_prompt() {
        let block = "[Verse - Piano]\n啦啦啦啦啦啦啦啦\n啦啦啦啦啦啦啦啦\n\n";
        let long = format!("STYLE: pop\nBPM: 100\nMETRE: 4\nLYRICS:\n{}", block.repeat(200));
        let draft = finish(parse_draft(&long)).unwrap();
        assert!(draft.style.chars().count() + draft.lyrics.chars().count() <= CONTRACT_CHARS);
        assert!(draft.lyrics.ends_with("啦啦啦啦啦啦啦啦"));
    }

    #[test]
    fn thinking_is_not_part_of_the_draft() {
        let draft = parse_draft("<think>maybe jazz</think>\nTITLE: Blue\nSTYLE: cool jazz trio\nLYRICS:\n");
        assert_eq!(draft.title, "Blue");
        assert_eq!(parse_draft("<think>still thinking"), SongDraft::default());
    }

    #[test]
    fn tags_only_matches_the_models_instrumental_rule() {
        assert!(!sings("[Intro]\n[Guitar Solo - Lead] [Fade]\n"));
        assert!(sings("[Outro]\n(不停下) [layered harmonies]"));
    }

    #[test]
    fn the_conversation_keeps_recent_drafts_and_ends_with_the_request() {
        let history: Vec<Turn> = (0..6)
            .map(|index| Turn {
                request: format!("ask {index}"),
                draft: format!("TITLE: {index}"),
            })
            .collect();
        let messages = messages(&history, "  happier  ", None);
        assert_eq!(messages[0].role, "system");
        assert_eq!(messages.len(), 1 + HISTORY_TURNS * 2 + 1);
        assert_eq!(messages[1].content, "ask 2");
        assert_eq!(messages.last().unwrap().content, "happier");
    }

    #[test]
    fn a_reference_is_matched_by_language_and_style() {
        let examples = vec![
            Reference {
                language: "en".into(),
                family: "Rock".into(),
                style: "Punk Rock".into(),
                caption: "punk".into(),
                lyrics: "[Verse]\nla".into(),
            },
            Reference {
                language: "zh".into(),
                family: "Folk".into(),
                style: "Contemporary Folk".into(),
                caption: "folk".into(),
                lyrics: "[Verse]\n啦".into(),
            },
            Reference {
                language: "instrumental".into(),
                family: "Jazz".into(),
                style: "Jazz".into(),
                caption: "jazz".into(),
                lyrics: "[Intro]".into(),
            },
        ];
        assert_eq!(pick_reference(&examples, "离开家乡的民谣").unwrap().caption, "folk");
        assert_eq!(pick_reference(&examples, "a punk rock anthem").unwrap().caption, "punk");
        assert_eq!(pick_reference(&examples, "下雨夜里的钢琴曲，不要人声").unwrap().caption, "jazz");
        let sent = messages(&[], "hi", Some(&examples[0]));
        assert!(sent[0].content.contains("STYLE: punk"));
    }

    #[test]
    fn a_stored_song_becomes_a_draft_the_writer_can_change() {
        let song = SongDraft {
            title: "Blue".into(),
            style: "cool jazz".into(),
            lyrics: "[Verse]\nla".into(),
            bpm: Some(90),
            key: Some("D minor".into()),
            ..Default::default()
        };
        let draft = parse_draft(&draft_text(&song));
        assert_eq!(draft.title, "Blue");
        assert_eq!(draft.lyrics, "[Verse]\nla");
        assert_eq!(draft.bpm, Some(90));
        assert_eq!(draft.key.as_deref(), Some("D minor"));
        assert_eq!(draft.duration_seconds, None);
    }
}
