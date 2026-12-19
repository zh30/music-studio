//! Interface copy for the two locales that ship. Adding a language is a new
//! `Locale` and a new arm in `t`. Views never concatenate sentence fragments.

/// Locales with translated interface copy. Hindi, Spanish, Modern Standard
/// Arabic, French, Bengali, and Portuguese are not locales here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    En,
    ZhHans,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    LeftToRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyKey {
    CaptionPlaceholder,
    /// Generate was clicked and the caption is still empty.
    CaptionRequired,
    LyricsLabel,
    LyricsEmpty,
    Generate,
    Stop,
    PlanLabel,
    PlanBpm,
    PlanKey,
    PlanMetre,
    PlanDuration,
    PlanSeed,
    PlayingPartial,
    ScoreLabel,
    ScoreRedoBar,
    ScoreRegenerate,
    CoverLabel,
    CoverNeedsSheetsage,
    LibraryLabel,
    LibraryEmpty,
    ExportLabel,
    ExportAudioOnly,
    SeedMismatch,
    /// Shown when Generate has a request and no inference process is attached.
    WorkerAbsent,
    /// The inference process is up and the model files are not on this machine.
    WeightsMissing,
    /// Weight files are arriving on disk. The byte line next to this sentence is data.
    WeightsDownloading,
    /// `acemusic` was found and its service did not become ready.
    ServiceDidNotStart,
    /// The process was up and the song still failed.
    WorkerFailed,
    InferenceMlx,
    InferenceVllm,
    InferenceTransformers,
    InferenceNanovllm,
    InferenceLlamaCpp,
    /// Starts an empty prompt. The library keeps the song on screen.
    NewSong,
    Play,
    Pause,
    /// Placeholder in a plan override: empty means the plan decides.
    PlanAuto,
    /// Placeholder in the seed field: empty means the service draws one.
    SeedRandom,
    /// Generate was accepted and no plan has arrived.
    WritingPlan,
    /// The plan is here and no audio is committed yet.
    WritingFirstWindow,
    Instrumental,
    /// Menu item. It opens the save panel.
    ExportMenu,
    Exported,
    ExportFailed,
    ShowInFinder,
    MenuFile,
    MenuEdit,
    MenuSong,
    MenuView,
    MenuWindow,
    MenuLanguage,
    About,
    Hide,
    HideOthers,
    ShowAll,
    Quit,
    Cut,
    Copy,
    Paste,
    SelectAll,
    ShowSidebar,
    HideSidebar,
    Minimize,
    Zoom,
    /// The first line of the simple view.
    AskHeadline,
    AskPlaceholder,
    AskRefine,
    AskSend,
    AskRevise,
    AgentWriting,
    AgentDownloading,
    AgentLoading,
    AgentUnavailable,
    AgentDownloadFailed,
    AgentRuntimeFailed,
    AgentEmpty,
    StyleLabel,
    /// The agent view: ask in your own words.
    ViewSimple,
    /// The full prompt: caption, lyrics, plan, score.
    ViewAdvanced,
    /// Under the headline on the simple view.
    AskSubheadline,
    /// Above the example chips on the simple view.
    SuggestionsLabel,
    /// Writer or ACE files are not ready yet, before the first ask.
    PreparingLocal,
    /// The writer is shaping caption and lyrics from a vague request.
    AgentThinking,
    /// Audio is starting after the plan exists.
    WritingFirstAudio,
    /// The first committed audio is playable while generation continues.
    ReadyToListen,
}

pub fn direction(_locale: Locale) -> Direction {
    Direction::LeftToRight
}

/// `zh` and `zh-Hans` select Chinese. Anything else, including an empty tag, is English.
pub fn locale_from_lang(lang: &str) -> Locale {
    let lang = lang.trim().to_ascii_lowercase();
    let primary = lang.split(['_', '-']).next().unwrap_or("");
    if primary == "zh" {
        Locale::ZhHans
    } else {
        Locale::En
    }
}

/// Requests offered under the simple view's box. Each is a whole sentence a person might type.
pub fn suggestions(locale: Locale) -> &'static [&'static str] {
    match locale {
        Locale::En => &[
            "A warm birthday song for my mom, sung in English",
            "Quiet piano for a rainy night, no singing",
            "Lo-fi beats to study to, no vocals",
        ],
        Locale::ZhHans => &[
            "给妈妈的生日歌，温暖一点，用中文唱",
            "下雨夜里听的安静钢琴曲，不要人声",
            "学习时听的 Lo-fi 音乐，不要人声",
        ],
    }
}

pub fn t(locale: Locale, key: CopyKey) -> &'static str {
    match (locale, key) {
        (Locale::En, CopyKey::CaptionPlaceholder) => "A song, in one sentence.",
        (Locale::ZhHans, CopyKey::CaptionPlaceholder) => "用一句话写一首歌。",
        (Locale::En, CopyKey::CaptionRequired) => "Write one sentence before generating.",
        (Locale::ZhHans, CopyKey::CaptionRequired) => "生成之前先写一句话。",
        (Locale::En, CopyKey::LyricsLabel) => "Lyrics",
        (Locale::ZhHans, CopyKey::LyricsLabel) => "歌词",
        (Locale::En, CopyKey::LyricsEmpty) => "Empty means instrumental.",
        (Locale::ZhHans, CopyKey::LyricsEmpty) => "留空则是器乐。",
        (Locale::En, CopyKey::Generate) => "Generate",
        (Locale::ZhHans, CopyKey::Generate) => "生成",
        (Locale::En, CopyKey::Stop) => "Stop",
        (Locale::ZhHans, CopyKey::Stop) => "停止",
        (Locale::En, CopyKey::PlanLabel) => "Plan",
        (Locale::ZhHans, CopyKey::PlanLabel) => "计划",
        (Locale::En, CopyKey::PlanBpm) => "Tempo",
        (Locale::ZhHans, CopyKey::PlanBpm) => "速度",
        (Locale::En, CopyKey::PlanKey) => "Key",
        (Locale::ZhHans, CopyKey::PlanKey) => "调",
        (Locale::En, CopyKey::PlanMetre) => "Metre",
        (Locale::ZhHans, CopyKey::PlanMetre) => "拍号",
        (Locale::En, CopyKey::PlanDuration) => "Length",
        (Locale::ZhHans, CopyKey::PlanDuration) => "时长",
        (Locale::En, CopyKey::PlanSeed) => "Seed",
        (Locale::ZhHans, CopyKey::PlanSeed) => "种子",
        (Locale::En, CopyKey::PlayingPartial) => "Playing while the rest is written.",
        (Locale::ZhHans, CopyKey::PlayingPartial) => "其余部分还在写，先听这里。",
        (Locale::En, CopyKey::ScoreLabel) => "Score",
        (Locale::ZhHans, CopyKey::ScoreLabel) => "乐谱",
        (Locale::En, CopyKey::ScoreRedoBar) => "Redo from this bar",
        (Locale::ZhHans, CopyKey::ScoreRedoBar) => "从这一小节重写",
        (Locale::En, CopyKey::ScoreRegenerate) => "Regenerate audio",
        (Locale::ZhHans, CopyKey::ScoreRegenerate) => "按乐谱重新生成",
        (Locale::En, CopyKey::CoverLabel) => "Cover",
        (Locale::ZhHans, CopyKey::CoverLabel) => "翻唱",
        (Locale::En, CopyKey::CoverNeedsSheetsage) => {
            "This recording has no score. Transcribe it with SheetSage2. That is a separate install, and it is not bundled."
        }
        (Locale::ZhHans, CopyKey::CoverNeedsSheetsage) => {
            "这段录音没有乐谱。用 SheetSage2 转写。它要单独安装，不随本软件提供。"
        }
        (Locale::En, CopyKey::LibraryLabel) => "Library",
        (Locale::ZhHans, CopyKey::LibraryLabel) => "曲库",
        (Locale::En, CopyKey::LibraryEmpty) => "The library has no songs.",
        (Locale::ZhHans, CopyKey::LibraryEmpty) => "曲库里还没有歌。",
        (Locale::En, CopyKey::ExportLabel) => "Export audio and score",
        (Locale::ZhHans, CopyKey::ExportLabel) => "导出音频和乐谱",
        (Locale::En, CopyKey::ExportAudioOnly) => "This song has no score. Audio only.",
        (Locale::ZhHans, CopyKey::ExportAudioOnly) => "这首没有乐谱，只导出音频。",
        (Locale::En, CopyKey::SeedMismatch) => {
            "This seed matches only the same weights, backend, and precision."
        }
        (Locale::ZhHans, CopyKey::SeedMismatch) => "相同的种子只在相同的权重、后端和精度下得到同一首歌。",
        (Locale::En, CopyKey::WorkerAbsent) => "No inference process is running.",
        (Locale::ZhHans, CopyKey::WorkerAbsent) => "推理进程没有在运行。",
        (Locale::En, CopyKey::WeightsMissing) => {
            "ACE-Music-V1-Flash is not installed on this machine."
        }
        (Locale::ZhHans, CopyKey::WeightsMissing) => "这台机器上还没有安装 ACE-Music-V1-Flash。",
        (Locale::En, CopyKey::WeightsDownloading) => "Downloading ACE-Music-V1-Flash.",
        (Locale::ZhHans, CopyKey::WeightsDownloading) => "正在下载 ACE-Music-V1-Flash。",
        (Locale::En, CopyKey::ServiceDidNotStart) => "The ACE Music service did not start.",
        (Locale::ZhHans, CopyKey::ServiceDidNotStart) => "ACE Music 的服务没有启动。",
        (Locale::En, CopyKey::WorkerFailed) => "The song did not finish.",
        (Locale::ZhHans, CopyKey::WorkerFailed) => "这首歌没有写完。",
        (Locale::En, CopyKey::InferenceMlx) => "Inference: MLX",
        (Locale::ZhHans, CopyKey::InferenceMlx) => "推理：MLX",
        (Locale::En, CopyKey::InferenceVllm) => "Inference: vLLM",
        (Locale::ZhHans, CopyKey::InferenceVllm) => "推理：vLLM",
        (Locale::En, CopyKey::InferenceTransformers) => "Inference: Transformers",
        (Locale::ZhHans, CopyKey::InferenceTransformers) => "推理：Transformers",
        (Locale::En, CopyKey::InferenceNanovllm) => "Inference: nanovllm",
        (Locale::ZhHans, CopyKey::InferenceNanovllm) => "推理：nanovllm",
        (Locale::En, CopyKey::InferenceLlamaCpp) => "Inference: llama.cpp",
        (Locale::ZhHans, CopyKey::InferenceLlamaCpp) => "推理：llama.cpp",
        (Locale::En, CopyKey::NewSong) => "New Song",
        (Locale::ZhHans, CopyKey::NewSong) => "新歌曲",
        (Locale::En, CopyKey::Play) => "Play",
        (Locale::ZhHans, CopyKey::Play) => "播放",
        (Locale::En, CopyKey::Pause) => "Pause",
        (Locale::ZhHans, CopyKey::Pause) => "暂停",
        (Locale::En, CopyKey::PlanAuto) => "Auto",
        (Locale::ZhHans, CopyKey::PlanAuto) => "自动",
        (Locale::En, CopyKey::SeedRandom) => "Random",
        (Locale::ZhHans, CopyKey::SeedRandom) => "随机",
        (Locale::En, CopyKey::WritingPlan) => "Planning tempo and key…",
        (Locale::ZhHans, CopyKey::WritingPlan) => "正在安排速度和调性…",
        (Locale::En, CopyKey::WritingFirstWindow) => "Writing the first part you can hear…",
        (Locale::ZhHans, CopyKey::WritingFirstWindow) => "正在生成第一段可以听的部分…",
        (Locale::En, CopyKey::WritingFirstAudio) => "Writing the first part you can hear…",
        (Locale::ZhHans, CopyKey::WritingFirstAudio) => "正在生成第一段可以听的部分…",
        (Locale::En, CopyKey::ReadyToListen) => {
            "You can listen now. The rest is still being written."
        }
        (Locale::ZhHans, CopyKey::ReadyToListen) => "可以试听了，其余部分还在写。",
        (Locale::En, CopyKey::Instrumental) => "Instrumental",
        (Locale::ZhHans, CopyKey::Instrumental) => "器乐",
        (Locale::En, CopyKey::ExportMenu) => "Export Audio and Score…",
        (Locale::ZhHans, CopyKey::ExportMenu) => "导出音频和乐谱…",
        (Locale::En, CopyKey::Exported) => "Exported.",
        (Locale::ZhHans, CopyKey::Exported) => "已导出。",
        (Locale::En, CopyKey::ExportFailed) => "The file could not be written.",
        (Locale::ZhHans, CopyKey::ExportFailed) => "文件没有写成。",
        (Locale::En, CopyKey::ShowInFinder) => "Show in Finder",
        (Locale::ZhHans, CopyKey::ShowInFinder) => "在访达中显示",
        (Locale::En, CopyKey::MenuFile) => "File",
        (Locale::ZhHans, CopyKey::MenuFile) => "文件",
        (Locale::En, CopyKey::MenuEdit) => "Edit",
        (Locale::ZhHans, CopyKey::MenuEdit) => "编辑",
        (Locale::En, CopyKey::MenuSong) => "Song",
        (Locale::ZhHans, CopyKey::MenuSong) => "歌曲",
        (Locale::En, CopyKey::MenuView) => "View",
        (Locale::ZhHans, CopyKey::MenuView) => "显示",
        (Locale::En, CopyKey::MenuWindow) => "Window",
        (Locale::ZhHans, CopyKey::MenuWindow) => "窗口",
        (Locale::En, CopyKey::MenuLanguage) => "Language",
        (Locale::ZhHans, CopyKey::MenuLanguage) => "语言",
        (Locale::En, CopyKey::About) => "About Music Studio",
        (Locale::ZhHans, CopyKey::About) => "关于 Music Studio",
        (Locale::En, CopyKey::Hide) => "Hide Music Studio",
        (Locale::ZhHans, CopyKey::Hide) => "隐藏 Music Studio",
        (Locale::En, CopyKey::HideOthers) => "Hide Others",
        (Locale::ZhHans, CopyKey::HideOthers) => "隐藏其他",
        (Locale::En, CopyKey::ShowAll) => "Show All",
        (Locale::ZhHans, CopyKey::ShowAll) => "全部显示",
        (Locale::En, CopyKey::Quit) => "Quit Music Studio",
        (Locale::ZhHans, CopyKey::Quit) => "退出 Music Studio",
        (Locale::En, CopyKey::Cut) => "Cut",
        (Locale::ZhHans, CopyKey::Cut) => "剪切",
        (Locale::En, CopyKey::Copy) => "Copy",
        (Locale::ZhHans, CopyKey::Copy) => "拷贝",
        (Locale::En, CopyKey::Paste) => "Paste",
        (Locale::ZhHans, CopyKey::Paste) => "粘贴",
        (Locale::En, CopyKey::SelectAll) => "Select All",
        (Locale::ZhHans, CopyKey::SelectAll) => "全选",
        (Locale::En, CopyKey::ShowSidebar) => "Show Sidebar",
        (Locale::ZhHans, CopyKey::ShowSidebar) => "显示边栏",
        (Locale::En, CopyKey::HideSidebar) => "Hide Sidebar",
        (Locale::ZhHans, CopyKey::HideSidebar) => "隐藏边栏",
        (Locale::En, CopyKey::Minimize) => "Minimize",
        (Locale::ZhHans, CopyKey::Minimize) => "最小化",
        (Locale::En, CopyKey::Zoom) => "Zoom",
        (Locale::ZhHans, CopyKey::Zoom) => "缩放",
        (Locale::En, CopyKey::AskHeadline) => "What song shall we make?",
        (Locale::ZhHans, CopyKey::AskHeadline) => "想要一首什么样的歌？",
        (Locale::En, CopyKey::AskSubheadline) => {
            "Describe it in one sentence. I’ll shape the rest and start the music."
        }
        (Locale::ZhHans, CopyKey::AskSubheadline) => {
            "用一句话说出你想听的歌，剩下的交给我来写并生成。"
        }
        (Locale::En, CopyKey::SuggestionsLabel) => "Tap to try",
        (Locale::ZhHans, CopyKey::SuggestionsLabel) => "点一下就能试",
        (Locale::En, CopyKey::AskPlaceholder) => "A warm birthday song for my mom, sung in English",
        (Locale::ZhHans, CopyKey::AskPlaceholder) => "比如：给妈妈的生日歌，温暖一点，用中文唱",
        (Locale::En, CopyKey::AskRefine) => "Ask for a change: happier, shorter, a male voice…",
        (Locale::ZhHans, CopyKey::AskRefine) => "想改哪里？比如：再欢快一点、短一点、换成男声…",
        (Locale::En, CopyKey::AskSend) => "Create",
        (Locale::ZhHans, CopyKey::AskSend) => "创作",
        (Locale::En, CopyKey::AskRevise) => "Revise",
        (Locale::ZhHans, CopyKey::AskRevise) => "修改",
        (Locale::En, CopyKey::AgentWriting) => "Writing the lyrics…",
        (Locale::ZhHans, CopyKey::AgentWriting) => "正在写歌词…",
        (Locale::En, CopyKey::AgentThinking) => "Shaping your song…",
        (Locale::ZhHans, CopyKey::AgentThinking) => "正在构思这首歌…",
        (Locale::En, CopyKey::PreparingLocal) => "Getting local models ready. This happens once.",
        (Locale::ZhHans, CopyKey::PreparingLocal) => "正在准备本地模型，只需要一次。",
        (Locale::En, CopyKey::AgentDownloading) => "Getting the lyric writer ready. This happens once.",
        (Locale::ZhHans, CopyKey::AgentDownloading) => "正在准备写词模型，只需要一次。",
        (Locale::En, CopyKey::AgentLoading) => "Loading the lyric writer…",
        (Locale::ZhHans, CopyKey::AgentLoading) => "正在载入写词模型…",
        (Locale::En, CopyKey::AgentUnavailable) => "Automatic lyrics aren’t available. Use Advanced to make music directly, or connect a local writer.",
        (Locale::ZhHans, CopyKey::AgentUnavailable) => "自动写词不可用。可切到「专业」直接生成音乐，或连接本机写词服务。",
        (Locale::En, CopyKey::AgentDownloadFailed) => "The lyric writer could not be downloaded. Check the connection and try again.",
        (Locale::ZhHans, CopyKey::AgentDownloadFailed) => "写词模型没有下载成功。检查网络后再试一次。",
        (Locale::En, CopyKey::AgentRuntimeFailed) => "The lyric writer stopped. Try again.",
        (Locale::ZhHans, CopyKey::AgentRuntimeFailed) => "写词模型中断了，请再试一次。",
        (Locale::En, CopyKey::AgentEmpty) => "No song came back. Try saying it another way.",
        (Locale::ZhHans, CopyKey::AgentEmpty) => "没有写出歌来，换个说法试试。",
        (Locale::En, CopyKey::StyleLabel) => "Style",
        (Locale::ZhHans, CopyKey::StyleLabel) => "风格",
        (Locale::En, CopyKey::ViewSimple) => "Simple",
        (Locale::ZhHans, CopyKey::ViewSimple) => "简单",
        (Locale::En, CopyKey::ViewAdvanced) => "Advanced",
        (Locale::ZhHans, CopyKey::ViewAdvanced) => "专业",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_english_and_chinese() {
        let keys = [
            CopyKey::CaptionPlaceholder,
            CopyKey::CaptionRequired,
            CopyKey::LyricsLabel,
            CopyKey::LyricsEmpty,
            CopyKey::Generate,
            CopyKey::Stop,
            CopyKey::PlanLabel,
            CopyKey::PlanBpm,
            CopyKey::PlanKey,
            CopyKey::PlanMetre,
            CopyKey::PlanDuration,
            CopyKey::PlanSeed,
            CopyKey::PlayingPartial,
            CopyKey::ScoreLabel,
            CopyKey::ScoreRedoBar,
            CopyKey::ScoreRegenerate,
            CopyKey::CoverLabel,
            CopyKey::CoverNeedsSheetsage,
            CopyKey::LibraryLabel,
            CopyKey::LibraryEmpty,
            CopyKey::ExportLabel,
            CopyKey::ExportAudioOnly,
            CopyKey::SeedMismatch,
            CopyKey::WorkerAbsent,
            CopyKey::WeightsMissing,
            CopyKey::WeightsDownloading,
            CopyKey::ServiceDidNotStart,
            CopyKey::WorkerFailed,
            CopyKey::InferenceMlx,
            CopyKey::InferenceVllm,
            CopyKey::InferenceTransformers,
            CopyKey::InferenceNanovllm,
            CopyKey::InferenceLlamaCpp,
            CopyKey::NewSong,
            CopyKey::Play,
            CopyKey::Pause,
            CopyKey::PlanAuto,
            CopyKey::SeedRandom,
            CopyKey::WritingPlan,
            CopyKey::WritingFirstWindow,
            CopyKey::Instrumental,
            CopyKey::ExportMenu,
            CopyKey::Exported,
            CopyKey::ExportFailed,
            CopyKey::ShowInFinder,
            CopyKey::MenuFile,
            CopyKey::MenuEdit,
            CopyKey::MenuSong,
            CopyKey::MenuView,
            CopyKey::MenuWindow,
            CopyKey::MenuLanguage,
            CopyKey::About,
            CopyKey::Hide,
            CopyKey::HideOthers,
            CopyKey::ShowAll,
            CopyKey::Quit,
            CopyKey::Cut,
            CopyKey::Copy,
            CopyKey::Paste,
            CopyKey::SelectAll,
            CopyKey::ShowSidebar,
            CopyKey::HideSidebar,
            CopyKey::Minimize,
            CopyKey::Zoom,
            CopyKey::AskHeadline,
            CopyKey::AskSubheadline,
            CopyKey::SuggestionsLabel,
            CopyKey::AskPlaceholder,
            CopyKey::AskRefine,
            CopyKey::AskSend,
            CopyKey::AskRevise,
            CopyKey::PreparingLocal,
            CopyKey::AgentWriting,
            CopyKey::AgentThinking,
            CopyKey::WritingFirstAudio,
            CopyKey::ReadyToListen,
            CopyKey::AgentDownloading,
            CopyKey::AgentLoading,
            CopyKey::AgentUnavailable,
            CopyKey::AgentDownloadFailed,
            CopyKey::AgentRuntimeFailed,
            CopyKey::AgentEmpty,
            CopyKey::StyleLabel,
            CopyKey::ViewSimple,
            CopyKey::ViewAdvanced,
        ];
        for key in keys {
            let en = t(Locale::En, key);
            let zh = t(Locale::ZhHans, key);
            assert!(!en.is_empty(), "{key:?}");
            assert!(!zh.is_empty(), "{key:?}");
            assert_ne!(en, zh, "{key:?}");
        }
    }

    #[test]
    fn both_shipping_locales_are_left_to_right() {
        assert_eq!(direction(Locale::En), Direction::LeftToRight);
        assert_eq!(direction(Locale::ZhHans), Direction::LeftToRight);
    }

    #[test]
    fn language_tags_pick_only_the_two_shipping_locales() {
        assert_eq!(locale_from_lang("zh-Hans"), Locale::ZhHans);
        assert_eq!(locale_from_lang("zh_CN"), Locale::ZhHans);
        assert_eq!(locale_from_lang("en-US"), Locale::En);
        assert_eq!(locale_from_lang("hi"), Locale::En);
        assert_eq!(locale_from_lang(""), Locale::En);
    }
}
