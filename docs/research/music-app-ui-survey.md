# AI 音乐产品创作界面与 macOS 原生设计调研

调研日期：2026-12（以下网页均在本次调研中读取）。目的：为 Music Studio（GPUI 原生桌面应用，封装 ACE-Music-V1-Flash）的界面重设计提供依据。产品约束以仓库内 `DESIGN.md` 为准：caption 必填、歌词可选（空即器乐）、先出 plan（`96 · A minor · 4/4 · 3:20`）、可选 ABC 乐谱、首个 30.72 s 窗口即可播放、曲库在本机。

说明：第三方网页内容均已改写转述，未大段引用。凡标注"未核实"的内容，我没有找到一手来源或无法打开页面。

---

## 1. AI 音乐产品

### 1.1 Suno

**静止布局。** Create 页左侧是创作表单，同一页内有一个 Workspace 歌曲列表；Workspace 选择器在 Create 按钮上方，可以在这里新建 Workspace（[help.suno.com/4326849](https://help.suno.com/en/articles/4326849)）。新生成的歌默认是 Link-Only，会出现在 Library 和 Create 页的 Workspace 里（[help.suno.com/2551361](https://help.suno.com/en/articles/2551361)）。播放器是全局会话播放器，位于页面右侧（二手：[jackrighteous mailbag](https://jackrighteous.com/blogs/guides-using-suno-ai-music-creation/mailbag-why-does-a-random-song-keep-playing-on-my-suno-page)）。

**模式与高级控件的披露。**
- Simple：只填一段描述。卡住时可以点骰子拿一个随机提示（[help.suno.com/2462273](https://help.suno.com/en/articles/2462273)）。
- Custom（v6 界面里叫 Advanced）：增加歌词、Styles 等字段（[help.suno.com/2415873](https://help.suno.com/en/articles/2415873)）。
- Creative Sliders 在 Custom 模式里。Weirdness 从 Safe 到 Chaos，50% 是常规结果；Style Influence 从 Loose 到 Strong（[help.suno.com/6141377](https://help.suno.com/en/articles/6141377)）。Exclude 和两个滑块都放在 Advanced Options 折叠区里（[suno.com/tools/instrumental-generator](https://suno.com/tools/instrumental-generator)）。
- v6 有 Simple / Advanced / Sounds 三种模式。Simple 可以接收音频、图片、视频等参考，系统自己判断该走 Cover、Remix 还是 Extend（二手：[jackrighteous v6 Create](https://jackrighteous.com/en-us/blogs/guides-using-suno-ai-music-creation/inside-suno-v6-create-simple-advanced-sounds-guide)）。官方 v6 博客确认可以用自然语言改某一段、改一句歌词，也可以用文本、音频、图片、视频作为输入（[suno.com/blog/introducing-v6](https://suno.com/blog/introducing-v6)）。

**生成进度与播放。** 每次 Create 生成两个版本，放进 Library，完成后会提示（Android 帮助：[help.suno.com/3726657](https://help.suno.com/en/articles/3726657)）。网页端是否能边生成边播放、进度怎么显示，我没有找到官方说明（未核实）。

**曲库与创作区的关系。** Library 是单独的标签页，默认按从新到旧排列（[help.suno.com/3726849](https://help.suno.com/en/articles/3726849)）。Workspace 是创作时用来整理歌曲的文件夹，支持 Shift/⌘ 多选批量移动（[help.suno.com/4326849](https://help.suno.com/en/articles/4326849)）。

**Extend / Cover / Remaster。** 都在歌曲的 ⋯ → Remix/Edit 菜单里。Extend 生成之后要选 "Get Whole Song" 才会把新旧两段拼成一首（[help.suno.com/2409601](https://help.suno.com/en/articles/2409601)）。

**Suno Studio。** 这是一个基于浏览器的"生成式音频工作站"（GAW），有多轨时间线、分轨、录音、调速，只对 Premier 开放（[help.suno.com/7940161](https://help.suno.com/en/articles/7940161)、[suno.com/blog/suno-studio](https://suno.com/blog/suno-studio)）。界面细节：
- 时间线底部有一个随上下文变化的 Context Bar，可以打开 Create 面板、Library 或上传入口。
- 选中歌曲后，右侧打开 Details 面板。
- 每次生成两个 take，放进 Take Lanes，可以 comp（拼接）。
- 空格键播放/暂停。项目自动保存，有带时间戳的 Versions。
- Export 按钮在右上角（以上均见 [help.suno.com/7940161](https://help.suno.com/en/articles/7940161)）。
- 在 Studio 里，曲库是窗口右侧的 dock，按 4 开关。可以单击试听，也可以用上下方向键逐首试听。底部固定一个迷你播放器。Suno 解释放在右侧是因为浏览起来更自然（[help.suno.com/13670849](https://help.suno.com/en/articles/13670849)）。
- Studio 2.0（2026-08）加入了自动化、效果器、MIDI 和合成器（[help.suno.com/13670529](https://help.suno.com/en/articles/13670529)）。

**用户评价。**
- 批评：2026-09-18 前后，Suno 推送新网页 UI 后又部分回滚。用户抱怨找不到 Custom 模式、输入框变成左侧细条、歌词和 Styles 栏打不开，还有人吐槽界面隔几天就改一次（日文用户汇总，含 reddit 引述：[note.com/ocharuru0208](https://note.com/ocharuru0208/n/ncf38668546b5)）。
- v6 模型的音质也被批评（[edm.com](https://edm.com/news/suno-own-users-revolting-against-v6-ai-model-ai-slop/)）。
- 2026-09 起有下载数量上限（二手：[aiunpacker](https://aiunpacker.com/reviews/suno)）。
- 好评：评测普遍认为 Suno 比 ElevenLabs 更快、更容易上手（[geeky-gadgets](https://www.geeky-gadgets.com/elevenlabs-music-review/)）。

### 1.2 Udio

**静止布局。** 应用有 Home、Create、Library 几个页面。播放器在每个页面都可见（[help.udio.com 界面导览](https://help.udio.com/en/articles/10716509-explore-the-udio-interface)）。提示词框下方会出现风格标签的自动补全（[Prompt Like a Master](https://help.udio.com/en/articles/10716541-prompt-like-a-master)）。

**高级控件。** Create 页用滑块和字段微调（同上导览页）。Advanced Controls 是一个开关，里面包含 extension 的相关选项（[udio.com/blog 订阅与 inpainting](https://www.udio.com/blog/introducing-subscriptions-and-inpainting)）。Manual Mode 默认关闭，关闭时模型可能会改写提示词（社区知识库：[SUCC](https://succ.gitbook.io/succ-udio-knowledge-base/song-creation/advanced-controls/manual-mode)）。

**Extend。**
- 在歌曲标题旁点 Extend 进入 Extend Mode。原提示词会预先填好，并显示原曲预览。
- 位置可选：之前、之后、Intro、Outro，或者 Crop & Extend。最多扩展 10 段。
- 歌词留空即为器乐段（[help.udio.com Extend](https://help.udio.com/en/articles/10732568-extend-your-song)）。
- 每次 Create、Extend、Remix、Inpaint 或 Edit 都会生成两首（[credits](https://help.udio.com/en/articles/10739134-credits-and-credit-limits)）。

**Sessions（时间线视图）。**
- 可以从 Library 或歌曲页进入。在时间线上做扩展或替换某一段。
- 生成完后在 Take 1 / Take 2 之间切换，不满意就 Undo，支持 ⌘Z。
- 所有改动自动归到 Library 里的一个 Session 下（[help.udio.com Sessions](https://help.udio.com/en/articles/11649525-sessions-udio-s-timeline-editing-view)）。
- Inpaint 可以对上传音频的全部或一部分做选区重写（[help.udio.com 自有音频](https://help.udio.com/en/articles/10754328-create-music-with-your-own-audio)）。

**用户评价。** 2025-10-29 与 UMG 和解后，Udio 关闭了音频、视频和分轨下载，只临时开放过 48 小时的下载窗口，引发付费用户强烈不满和流失（[digitalmusicnews](https://www.digitalmusicnews.com/2025/10/31/udio-downloads-disabled-umg-deal/)、[techtimes](https://www.techtimes.com/articles/312457/20251103/udio-users-scramble-save-creations-universal-settlement-forces-policy-shift.htm)）。这对我们是反面教材：本地曲库加上随时可导出，本身就是卖点。

### 1.3 Mureka

- 创作页有三种入口：Agent、Custom、Remix（[mureka.ai 博客](https://www.mureka.ai/blog_en/create-music-with-mureka-agent-custom-remix.html)）。
  - Agent：对话式，可以逐轮修改歌词和音乐，也能要求拆分轨。
  - Custom：Lyrics、Style、Vocal 三块，另有参考音频。时长和 Wildness 放在 Advanced options 折叠区里。
  - Remix：保留旋律和歌词，换风格与编曲。
- FAQ 提到 Audio Reference 和 Vocal Gender 同时选时，以参考音频为准，所以建议只选一个（[mureka.ai/faq](https://www.mureka.ai/faq)）。互相冲突的控件同时暴露，会让用户困惑。
- 有一个面向 Ableton 的桌面版，把本地曲库、DAW 工程和生成功能连在一起（[mureka.ai/mureka-desktop](https://www.mureka.ai/mureka-desktop)）。具体 UI 未核实。
- 批评：有日本用户抱怨找不到取消订阅的入口（[note.com 同上](https://note.com/ocharuru0208/n/ncf38668546b5)，单一来源）。

### 1.4 ElevenLabs Music（ElevenMusic）

- **流程**（[文档](https://elevenlabs.io/docs/eleven-creative/products/music)）：
  - 先写自然语言提示，参考音频（约 30 s）和 Finetune 可选。
  - 设置 Variants 数量和 Duration（固定时长或 Auto）。
  - 官方建议先生成 30 s，再逐段往后加。
  - 生成后进入编辑器：改歌词、增删段落、调整每段时长、加风格关键词、对话式修改。
- **Composer**（2026-08）：按段落编辑和重生成，其余段落不动。每段可以单独调风格、速度、调性和时长。可以生成多个 take 并排试听，也可以重排结构（[博客](https://elevenlabs.io/blog/composer-section-by-section-song-editing-in-elevenmusic)）。
- 增加段落：段落左侧有 "+"（Add section below），或者在时间线末尾点 "+"（[帮助中心](https://elevenlabs.io/docs/help-center/product/core-capabilities/music/how-can-i-edit-my-track-add-or-remove-sections-or-change-the-style-of-a-specific-part-in-eleven-music)）。
- **评价**：音频清晰，单段重生成有用。缺点是界面不如 Suno、Udio 好用，外部歌词难以粘贴到各段，有 bug，历史版本还出现过丢失；3 个变体要等几分钟（[geeky-gadgets](https://www.geeky-gadgets.com/elevenlabs-music-review/)）。

### 1.5 Stable Audio

- 网页端从文本生成器乐、loop、stem 和音效。Stable Audio 3.0 不生成可辨识的人声。
- 长度用预设选择，例如 FULL MIX 和 0:30 LOOP。STEMS 是一个实验性输出开关。
- 支持 audio-to-audio，以及按秒标记区间做 inpaint（[stability.ai 说明页](https://stability.ai/explainers/make-music-online-with-ai-stable-audio-in-browser)）。
- audio-to-audio 用 "Input audio strength" 和 "Prompt strength" 两个滑块控制改动幅度（搜索摘要：[stableaudio.com user guide](https://stableaudio.com/user-guide/audio-to-audio)）。页面本身无法抓取，布局未核实。

### 1.6 Riffusion → Producer.ai → Google Flow Music

- 产品以对话为主：和名为 "Producer" 的 agent 聊天来写歌和改歌（[riffusion.com](https://www.riffusion.com/login)）。
- 2026-02 并入 Google Labs，2026-04 改名 Flow Music（二手：[ai-deck](https://ai-deck.app/ja/blog/flow-music/)）。
- Lyria 3.5 于 2026-07 上线，提供速度和时长控制（[blog.google](https://blog.google/innovation-and-ai/models-and-research/google-labs/lyria-3-5/)）。
- 具体界面截图和用户评价未核实。

### 1.7 横向结论

| 维度 | 共同做法 | 对我们的含义 |
| --- | --- | --- |
| 静止态 | 一个大输入框加一个主按钮；"Simple" 是默认 | 与 DESIGN.md 一致：caption 加 Generate |
| 高级控件 | 折叠区（Advanced Options）或单独模式（Custom、Advanced） | 单独模式切换在 Suno 改版时让用户找不到入口。我们用同一表面渐进披露，不做模式切换 |
| 多 take | Suno、Udio 每次出 2 首；ElevenLabs 可选变体数 | 我们靠 seed 出"另一首"。不默认出 2 首，因为本地推理时间宝贵 |
| 进度 | 多是完成后通知；Studio 类产品用 take lane | 我们能在 30.72 s 时就开播，这是竞品没有明确宣传的优势 |
| 曲库 | 独立页面或右侧 dock，单击即听，方向键逐首试听（Suno Studio） | 曲库应常驻侧栏，单击试听，↑↓ 逐首切换 |
| 局部编辑 | Extend、Inpaint、按段重生成 | 我们对应的是"从这一小节重写"，以小节为单位 |
| 信任 | Udio 关闭下载后用户流失 | 本地文件、随时导出，要在界面上说清楚 |

---

## 2. macOS 原生设计模式（以 Apple HIG 为主）

HIG 的页面是 JS 渲染的，正文通过 `developer.apple.com/tutorials/data/design/human-interface-guidelines/<page>.json` 读取。当前版本已经包含 Liquid Glass。

### 2.1 窗口与分栏
- **侧栏。**
  - 不要默认隐藏侧栏，以免用户找不到。
  - 在 View 菜单里提供 Show/Hide Sidebar，或者放一个显示/隐藏按钮。
  - 窗口变窄时可以自动收起侧栏，Mail 就是这样做的。
  - 关键操作不要放在侧栏底部，因为窗口底边常被拖到屏幕外。
  - 层级最多两级。（以上见 [Sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars)）
- **分栏。** macOS 的 split view 用 1 pt 细分隔线，可以拖动调整大小。被隐藏的面板要能用工具栏按钮和带快捷键的菜单命令恢复（[Split views](https://developer.apple.com/design/human-interface-guidelines/split-views)）。Keynote 就用分栏摆放导航、备注和 inspector。
- **inspector。** 一般放在 split view 的尾侧。底栏只放少量状态信息，内容多时改用 inspector（[Windows](https://developer.apple.com/design/human-interface-guidelines/windows)）。
- **窗口状态。** 失焦窗口的 traffic lights 变灰，并且不使用 materials，看起来更暗、更远（[Windows](https://developer.apple.com/design/human-interface-guidelines/windows)）。
- **布局。** 不要把控件或关键信息放在窗口底部（[Layout](https://developer.apple.com/design/human-interface-guidelines/layout)）。

### 2.2 标题栏与工具栏
- macOS 的工具栏在窗口框架顶部，可以和标题栏合为一体。工具栏按钮没有 bezel（[Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars)）。
- **标题。** 不要用应用名做窗口标题，标题控制在 15 个字符以内。如果标题显得多余，可以留空，Notes 就是这样做的。
- **分组与位置。** 最多 3 组。前缘放侧栏开关和标题；尾缘放 inspector 开关、搜索和唯一的主操作（prominent 样式）。
- **菜单。** 每个工具栏项都必须在菜单栏里有对应命令。
- **背景。** 少用自定义工具栏背景和着色控件，让内容层决定工具栏的观感。
- **GPUI 现状**（读取本机 `gpui-0.3.0` 源码）：
  - `TitlebarOptions { appears_transparent, traffic_light_position }` 可以做透明标题栏，并调整 traffic lights 的位置。
  - `WindowBackgroundAppearance::Blurred` 会在整个窗口下面垫一层 `NSVisualEffectView`（`gpui_platform_macos-0.3.0/src/window.rs` 约 1976 行）。只能整窗模糊，不能单独给侧栏一种 material。
  - `NativeView`（`gpui-0.3.0/src/window/native_view.rs`）可以嵌入 NSView，但只支持 macOS，并按不透明处理。

### 2.3 Materials 与 Vibrancy
- Liquid Glass 是浮在内容层之上的"功能层"，用于侧栏、工具栏这类控件和导航。内容层不要用 Liquid Glass。自定义控件要少用它。Liquid Glass 有 regular 和 clear 两种变体；clear 下面如果是明亮内容，建议加 35% 的暗色遮罩（[Materials](https://developer.apple.com/design/human-interface-guidelines/materials)）。
- macOS 提供多种标准 material 和 vibrant 颜色，背景混合模式分 behind-window 和 within-window 两种。要按语义挑选 material，不要按它呈现的颜色挑（同上）。
- 选择 Graphite 强调色时，窗口背景会从桌面图片取色（desktop tinting）。中性状态的自定义组件可以带一点透明度（[Dark Mode](https://developer.apple.com/design/human-interface-guidelines/dark-mode)）。
- 要测试"降低透明度"和"增强对比度"两个辅助功能设置（同上）。

### 2.4 字体（macOS 内置文本样式，SF Pro，macOS 不支持 Dynamic Type）
来源：[Typography](https://developer.apple.com/design/human-interface-guidelines/typography)。默认正文 13 pt，最小 10 pt。

| 样式 | 字重 | 字号/行高 (pt) |
| --- | --- | --- |
| Large Title | Regular | 26 / 32 |
| Title 1 | Regular | 22 / 26 |
| Title 2 | Regular | 17 / 22 |
| Title 3 | Regular | 15 / 20 |
| Headline | Bold | 13 / 16 |
| Body | Regular | 13 / 16 |
| Callout | Regular | 12 / 15 |
| Subheadline | Regular | 11 / 14 |
| Footnote / Caption 1 | Regular | 10 / 13 |
| Caption 2 | Medium | 10 / 13 |

- 系统字体会按字号自动调整字距。macOS 字距表中，13 pt 对应 −6/1000 em（约 −0.08 pt），12 pt 对应 0，17 pt 对应 −26/1000 em。
- 不要把系统字体打包进应用（同上页）。GPUI 应当按名称引用系统字体，并自己应用字距。

### 2.5 颜色、强调色、外观
- **强调色。** macOS 11 起应用可以设置自己的强调色，但只在用户的系统强调色设为 "multicolor" 时生效；否则一律使用用户选的颜色。固定颜色的侧栏图标不受影响（[Color](https://developer.apple.com/design/human-interface-guidelines/color)）。
- **语义色。** 使用 `labelColor`、`secondaryLabelColor`、`separatorColor`、`windowBackgroundColor`、`controlAccentColor`、`selectedContentBackgroundColor`、`keyboardFocusIndicatorColor` 等（同上，macOS 表格）。
- **系统色**（同上，unified 规格，浅色 / 深色）：

  | 颜色 | 浅色 RGB | 深色 RGB |
  | --- | --- | --- |
  | Blue | 0,136,255 | 0,145,255 |
  | Orange | 255,141,40 | 255,146,48 |
  | Red | 255,56,60 | 255,66,69 |
  | Green | 52,199,89 | 48,209,88 |
  | Indigo | 97,85,245 | 109,124,255 |
  | Teal | 0,195,208 | 0,210,224 |

- **外观。** 不要做应用内的外观设置，要跟随系统（包括 Auto 自动切换）。只有沉浸式媒体类应用才"在少数情况下"考虑只用深色。对比度最低 4.5:1，小字争取 7:1（[Dark Mode](https://developer.apple.com/design/human-interface-guidelines/dark-mode)）。
- **GPUI 现状。** `window.appearance()` 能区分 Light / VibrantLight / Dark / VibrantDark（`gpui-0.3.0/src/platform.rs` 3101 行），也有 `appearance_changed` 回调。我在源码里没找到读取 `controlAccentColor` 的接口，需要自己用 objc 调 `NSColor.controlAccentColor`（推断，未写代码验证）。

### 2.6 菜单与快捷键
- **菜单栏**（[The menu bar](https://developer.apple.com/design/human-interface-guidelines/the-menu-bar)）：
  - 使用系统默认菜单和顺序：App、File、Edit、View、自定义菜单、Window、Help。
  - 即使只有一个窗口，也要提供 Window 菜单，并包含 Minimize 和 Zoom。
  - View 菜单里的显示/隐藏项要反映当前状态，例如显示时写 "Hide Sidebar"。
  - "Export As…" 会询问文件名、位置和格式，导出后当前文档保持打开。
  - Settings… 只放应用级设置。
- **标准快捷键**（[Keyboards](https://developer.apple.com/design/human-interface-guidelines/keyboards)），不要挪作他用：
  - ⌘, 设置；⌘. 取消操作；⌘N 新建；⌘O 打开；⌘S 保存；⇧⌘S 另存为/复制。
  - ⌘W 关闭窗口；⌘Z / ⇧⌘Z 撤销/重做；⌘F 查找；⌃⌘F 全屏。
  - ⌥⌘I 显示 inspector 窗口；⌘I 显示 Info；⌘M 最小化；⌘H 隐藏；⌘Q 退出；⌘? 帮助。
- **GPUI 现状。** `cx.set_menus(...)` 生成原生菜单，并自动带上 keymap 里的快捷键（`gpui-0.3.0/src/app.rs` 3164 行）。

### 2.7 Sheet、Popover、文件面板、进度
- **Sheet**：圆角卡片浮在父窗口上，父窗口变暗。默认尺寸要合适。如果用户需要反复输入并观察结果，应该用 panel 代替 sheet（[Sheets](https://developer.apple.com/design/human-interface-guidelines/sheets)）。
- **Popover**：在 macOS 上可以拖出来变成独立 panel，外观变化要小（[Popovers](https://developer.apple.com/design/human-interface-guidelines/popovers)）。
- **文件面板**：用系统的打开和保存面板。保存面板可以加一个 accessory view，放额外选项，例如 Mail 的"包含附件"（[File management](https://developer.apple.com/design/human-interface-guidelines/file-management)）。GPUI 有 `prompt_for_new_path` 和 `prompt_for_paths`（`app.rs` 2289–2307 行），但我没确认它能否挂 accessory view（未核实）。
- **进度**：尽量用确定型进度。能算出时长时，要从不确定型切换到确定型。不要从圆形样式切换成条形样式（[Progress indicators](https://developer.apple.com/design/human-interface-guidelines/progress-indicators)）。

### 2.8 值得参考的原生创作类应用
- **Logic Pro**：顶部 Control bar 放走带和区域开关，可以自定义；inspector 显示的内容取决于当前选中项和键盘焦点（[Apple 支持：主窗口](https://support.apple.com/sr-rs/guide/logicpro/lgcpe9cc403a/10.7/mac/11.0)、[inspector](https://support.apple.com/is-is/guide/logicpro/lgcpe9cc3b1d/mac)）。借鉴点：每块区域都由工具栏按钮和快捷键切换显隐，而不是一直摆在那里。
- **GarageBand**：Library 和 Smart Controls 都是可开关的区域；Quick Help 在指针旁显示黄色气泡，也能放到浮动窗口里（[Smart Controls](https://support.apple.com/en-au/guide/garageband/gbndfd8fa312/mac)、[帮助](https://support.apple.com/en-ie/guide/garageband/gbnde4c4dcd6/10.4/mac/11.0)、[教育资料](https://education.apple.com/learning-center/T024633A-en_US)）。借鉴点：新手默认看到的很少，专业区域一键打开。
- **Ableton Note**：只有 iOS 版，Mac 上没有（[ableton.com/note](https://www.ableton.com/note/)）。可以借鉴"快速起草，再送到 Live"的定位，但没有 Mac 原生界面可参考。
- **Teenage Engineering**：官方的 macOS 软件 field kit 只用于和设备之间传文件（[teenage.engineering/guides/fieldkit](https://teenage.engineering/guides/fieldkit)）。TE 风格的桌面创作应用我没找到官方案例（未核实）。
- **Things 3**：获得 Apple Design Award，App Store 评价称它的界面不碍事（[App Store](https://apps.apple.com/us/app/things-3/id904237743)）。据报道它获得 2026 年 Mac App of the Year（[slashgear](https://www.slashgear.com/2338985/apple-2026-mac-app-of-year-award-winner/)，二手）。
- **Linear**：桌面版是 Electron 包装的网页应用，官方 changelog 里写过补上 macOS 的 "Hide Others"、右键菜单、窗口缩放，以及把前进/后退改成 ⌘[ ⌘]（[linear.app changelog](https://linear.app/changelog/2019-10-07-contextual-command-menu)）。说明"像原生"很大程度靠的是菜单、快捷键和窗口行为是否齐全，不只是渲染技术。
- **Arc**：我没找到一手资料说明它的技术栈和设计原则（未核实）。

**这些应用显得"原生"的共同点（归纳）：**
- 系统字体和语义色。
- 完整的菜单栏，快捷键与系统一致。
- 区域靠 ⌘ 快捷键显隐。
- 失焦时变灰。
- 使用系统的保存面板和 sheet。
- 不在底部放关键操作。

---

## 3. 建议的设计方向

### 3.0 与 DESIGN.md 的冲突，先说清楚
DESIGN.md 要求单栏、没有 inspector、曲库"盖在同一窗口上"。HIG 则建议不要默认隐藏侧栏，并且显隐要有菜单命令和快捷键。下面的方案保留单栏创作区和"无 inspector"，只把曲库改成一个可收起的原生侧栏。这一处偏离 DESIGN.md，需要产品负责人拍板。如果坚持曲库浮层，其余建议仍然适用。

### 3.1 窗口区域
- **窗口**：默认 1100×720 pt，最小 720×520 pt（两者都是我的建议值）。标题栏透明，与内容合一。traffic lights 放在侧栏顶部。
- **侧栏（曲库）**：宽 240 pt，可拖动范围 200–320 pt，用 1 pt 分隔线。窗口宽度小于 860 pt 时自动收起。
  - 首次启动且曲库为空时不显示侧栏，有了第一首歌后自动显示。HIG 要求不要默认隐藏侧栏，空曲库是我认为可以接受的例外。
  - 每行三项：标题（Body 13）、plan 行（Subheadline 11，`secondaryLabelColor`）、时长（等宽数字）。按日期分组（今天、本周、更早），用 Headline 13 作组名。
  - 单击试听，↑↓ 逐首试听（借鉴 Suno Studio），回车打开到创作区。
  - 侧栏背景用窗口级 `Blurred`，侧栏本身不再加自己的底色。创作区铺一层不透明的 `windowBackgroundColor`，这样视觉上只有侧栏"透"。
- **工具栏**：只有一行，高度与系统统一工具栏一致（约 52 pt，未核实精确值）。前缘是侧栏开关；中间留空，或显示当前歌曲标题（15 字符以内）；尾缘只放 Export。Generate 不放在工具栏里，因为它是内容层的唯一动词。
- **创作区（单栏）**：内容最大宽度 640 pt，水平居中，宽屏多出来的空间全部作为留白（沿用 DESIGN.md）。

### 3.2 静止态
- caption 输入框是全窗最大的字：28 pt SF Pro Regular，行高 34 pt，字距 −0.4 pt，最多 4 行。占位符用 `placeholderTextColor`。
- 下面一行是 "Lyrics / 歌词" 文字按钮（13 pt，`secondaryLabelColor`），提示文字 "Empty means instrumental."。展开后是 13 pt 的等宽多行编辑器，自动补全 `[Verse]`、`[Chorus]`。
- 右下角是 Generate 按钮：控件尺寸用 large，高 28 pt，背景用系统强调色。⌘↩ 触发。这与 HIG 的 prominent 主操作做法一致。
- 没有其他控件。

### 3.3 专业控件的披露（同一表面，没有模式切换）
- **Plan 行**：生成后出现在 caption 下方，用 15 pt 等宽数字。点击弹出 popover，宽 320 pt，内容如下：
  - 字段：bpm、key（下拉，拼写与模型一致）、metre、duration（≤600 s）、seed。
  - backend 和 precision 不一致时，显示一行提示。
  - 底部是一个折叠区 "Sampling"，放 LM/DiT 的各项旋钮和 "Reset to defaults"。
  - popover 可以拖出成为 panel，方便专业用户一边调一边听。
- **Score / 乐谱**：位于 ribbon 下方，是文字按钮。点开后在创作区内向下展开 ABC 编辑器，高 240 pt，可拖动，用 SF Mono 12 pt，上面是五线谱阅读视图。用 ⌥⌘S 开关（自定义快捷键，没有占用系统快捷键）。不做成 inspector，以保持单栏。
- **Redo from this bar**：在 ribbon 上右键，或者按住 ⌥ 悬停小节时出现。菜单栏的 Song 菜单里也有同名命令。
- **Cover / 翻唱**：放在曲库行的右键菜单和 Song 菜单里。需要 SheetSage2 时用 sheet 说明，文案沿用 DESIGN.md。

### 3.4 生成与播放状态
- 点 Generate 后，按钮变成 "Stop"，⌘. 也能停止（HIG 规定的取消快捷键）。
- 首个窗口出来之前，plan 行位置显示 "Writing the plan…"。plan 出来后，ribbon 区域显示一条不确定型细线（2 pt）。
- 首个窗口（30.72 s）就绪后，细线切换为确定型 ribbon（高 48 pt，波形用 `labelColor` 的 35% 透明度）。已提交的部分用实色。写入头用唯一的信号色，所以播放头和写入头要从视觉上分开：
  - 信号色（只用于写入头，2 pt 竖线）：深色模式 RGB 255,146,48，浅色模式 RGB 255,141,40（HIG 系统 Orange）。这是固定色，不跟随用户的强调色，类似 HIG 对固定色侧栏图标的例外处理。
  - 播放头：1 pt，`labelColor`。
- 状态文案 "Playing while the rest is written." 用 Subheadline 11 放在 ribbon 下方，生成结束后去掉。
- 空格播放/暂停；← → 以 5 s 为步长跳转；点 ribbon 定位。系统设置了"减少动态效果"时，ribbon 前进改为跳变（沿用 DESIGN.md）。
- 曲库里正在生成的那一行，在时长位置显示一个小圆形进度（12 pt，确定型，按 已写秒数 / plan 时长 计算）。

### 3.5 曲库
- 曲库即侧栏，⌃⌘S 显示/隐藏。View 菜单里放 "Show/Hide Library"，文字随状态变化。
- 搜索框在侧栏顶部，⌘F 聚焦。
- 右键菜单：Play、Reveal in Finder、Cover…、Duplicate with New Seed、Export…、Move to Trash（⌘⌫）。
- 文件就是磁盘上的真实文件，Reveal in Finder 能直接定位。这一点用来回应 Udio 关闭下载造成的信任问题。

### 3.6 要实现的原生细节清单
1. **菜单栏**：Music Studio（About、Settings… ⌘,、Hide ⌘H、Quit ⌘Q）、File（New Song ⌘N、Import ABC/Audio… ⌘O、Export Audio and Score… ⇧⌘E、Close ⌘W）、Edit（Undo/Redo、Cut/Copy/Paste、Find ⌘F）、View（Show/Hide Library ⌃⌘S、Show/Hide Score ⌥⌘S、Enter Full Screen ⌃⌘F）、Song（Generate ⌘↩、Stop ⌘.、Play/Pause Space、Regenerate Audio from Score ⇧⌘↩、Redo from This Bar、New Seed ⌘R）、Window（Minimize ⌘M、Zoom）、Help。
   - ⌃⌘S 是 Finder、Mail 等应用的惯例，但不在 HIG 的表格里（未核实）。⇧⌘E、⌘R、⇧⌘↩、⌥⌘S 是自定义的，避开了 HIG 列出的系统快捷键。
2. **外观**：跟随系统浅色/深色并实时切换，不做应用内开关。如果坚持 DESIGN.md 的"近黑底"，就只把深色模式调成近黑（RGB 18,18,20），浅色模式另做一套，不强制深色。
3. **颜色**：文本只用 `labelColor` 和 `secondaryLabelColor` 两级。分隔线用 `separatorColor`。选中行用 `selectedContentBackgroundColor`，窗口失焦时变灰。Generate 用 `controlAccentColor`，需要用 objc 自行读取。对比度不低于 4.5:1。
4. **字体**：SF Pro 系统字体，不打包。界面字号只用 28 / 15 / 13 / 11 四档。数字用等宽数字（tabular figures）。乐谱用 SF Mono。按 HIG 字距表设置 tracking。中文回退到 PingFang SC（未核实 GPUI 字体回退链）。
5. **窗口**：透明标题栏，调整 traffic lights 位置。失焦时取消模糊并降低对比。记住窗口尺寸和位置（GPUI 有 `native_window_state`）。支持全屏。窗口底部不放关键控件。
6. **文件**：导出用系统保存面板，默认文件名用歌曲标题，格式选择（WAV/FLAC/MP3 + ABC/MIDI/MusicXML）尽量放进 accessory view。做不到的话，先弹一个格式 sheet，再弹保存面板。支持把曲库行拖到 Finder 或 DAW 来导出文件（未验证 GPUI 是否支持拖出文件）。
7. **键盘**：Tab 顺序为 caption → 歌词 → Generate。焦点环用 `keyboardFocusIndicatorColor`。所有工具栏项在菜单里都有对应命令。
8. **辅助功能**：遵从"减少动态效果"、"降低透明度"（关闭 Blurred）和"增强对比度"。ribbon 要能被 VoiceOver 读出时长和进度。

### 3.7 未能核实的内容
- Suno 网页端是否能边生成边播放，以及进度怎么显示；Flow Music 和 Stable Audio 的实际布局；各产品当前界面的截图。我没有登录任何产品，所有界面描述都来自帮助文档和第三方文章。
- macOS 统一工具栏的精确高度、默认侧栏宽度：HIG 没有给出数字，文中的 pt 值是我的建议。
- GPUI 0.3 能否给单个区域加 material、能否读取系统强调色、保存面板能否挂 accessory view、能否拖出文件：只读了源码的一部分，没有写代码验证。
- Arc 和 TE 桌面创作软件的设计资料；Mureka 桌面版的界面。
