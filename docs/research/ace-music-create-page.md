# ACE Music「Create」页面调研：布局与交互

调研日期：2026-12-13。目的：为 Music Studio（GPUI 桌面应用，见 `DESIGN.md`）的重新设计提供参照。

ACE Music 有两套“生成页”，结构差别很大，下文分开写：

- **A. 托管站 acemusic.ai 的 Create 页**（商业产品，多模型、积分制，由 Gemini 做规划）。
- **B. 上游仓库 ACE-Music-V1-Flash 自带的本地页面**（`http://127.0.0.1:23765`，桌面版用 Tauri 包同一页面）。它和我们是同一个模型、同一套请求契约，参考价值更直接。

## 0. 来源与可验证程度

| 来源 | 获取方式 | 说明 |
| --- | --- | --- |
| https://acemusic.ai/ | web_fetch | 营销首页，静态 HTML，有正文 |
| https://acemusic.ai/create/ | curl | 未登录时重定向到 `/signup/?next=%2Fcreate%2F`，只能看到登录表单和 og 元数据（`og:title` = "Create Music \| ACE Music"） |
| https://acemusic.ai/public/index.html | curl | **Create 页的 HTML 模板本身**，公开可取，文案是 `{{…}}` 占位的 i18n 键 |
| https://acemusic.ai/public/app.js | curl | Create 页脚本，约 7100 行、未压缩，首行注释 `// ACE Music — Create page`，注释写得很细 |
| https://acemusic.ai/public/app.css | curl | Create 页样式，颜色、字体、尺寸都在里面 |
| https://acemusic.ai/public/prompt-roll.js | curl | 空输入框里“滚动示例提示词”的实现 |
| https://github.com/ACE-Music/ACE-Music-V1-Flash | GitHub API + raw | `docs/APP.md`、`docs/API.md`、`docs/PROMPTING.md`、`src/web/*`、`docs/images/app-page.png` |

**没能验证的：** 我没有登录托管站，所以没看到它实际渲染后的样子（没有截图），也没看到登录后才下发的数据，比如风格标签、示例提示词库、模型列表的实际内容。A 部分的结构来自模板和 JS 源码，视觉部分来自 CSS 变量，都不是目测。ACE-Step（ace-step/ACE-Step、ACE-Step-1.5）的 Gradio 界面我没去查。托管站只是把 “ACE-Step v1.5 XL” 列为一个可选的免费模型，上游本地页面并不引用它的 UI。我没有找官方 YouTube 和 X 上的视频。

---

## A. 托管站 acemusic.ai 的 Create 页

### A1. 整体分区（桌面宽度）

模板结构见 https://acemusic.ai/public/index.html：

```
┌ topbar：Logo · Explore · Developer · Studio · More · X · Discord │ Create/Library 图标 · 积分(Upgrade) · 头像 ┐
├ panes（横向 flex，间距 10px）──────────────────────────────────────────────────────────────┤
│ Create 窗格（约 66%）  ║ 可拖拽分隔条 ║  Library 窗格（约 34%）  │ Details 右栏（340px，点歌后滑出）│
├ player（底部播放条，没歌在放时隐藏）────────────────────────────────────────────────────────┤
```

- 两个窗格默认按 `--create-share: .66` 分宽度。Create 最小 440px，Library 最小 300px，整体最小 760px。中间 10px 的缝就是拖拽手柄（app.css 第 47–55、69、635 行）。
- 详情栏 `.detail` 默认宽度为 0，打开后以 `.42s` 的缓动展开到 340px。窗口窄时它改为浮在 Library 上方（app.css 第 2414–2416 行）。
- 手机上是另一套布局：mini player 和底部弹出的菜单卡片（app.js “the mini player: a phone's Create screen”，约第 6984 行）。

### A2. 两种模式：Idea / Custom

- 窗格顶部是一个分段开关，两个按钮写着 **Idea** 和 **Custom**。滑块用弹簧动画，切换时会先拉伸再回弹（app.js 第 730–747 行，app.css `.seg.slide`）。选过的模式存在 `localStorage.createMode`，下次打开还是这个模式。
- 开关右边是**模型选择按钮**。菜单里有三项（app.js 第 709 行 `MODEL_SAY`）：
  - `acemusic-v1`："World's No.1 music model. Powerful, ultra quality."
  - `acemusic-v1.1`："Plans every note before generating the sound. Best for songwriters."
  - `ace-step-1.5-xl`："Open-sourced legacy model. Completely free."
  - 输入里有旋律或乐谱、而当前模型读不了时，页面会自动换成能读的模型，并弹一条 toast，例如 "Switched to {model} to cover your song"（app.js 第 703–706 行）。
- 两种模式的输入**各自独立**，“nothing is cleared after a generation”（app.js 第 750–752 行注释）。

### A3. Idea 模式（新手路径，默认模式）

从上到下依次是（index.html `#ideaMode`）：

1. **一个大输入框**，高 240px，圆角 20px。placeholder 是 "Describe the music in your head"。
   - 框为空时，示例提示词在框里**滚动轮换**，取代静态 placeholder：新的一句从和上一句第一个不同的字母开始“打字”替换，每句停 3.2 秒。框获得焦点时滚动停住，句尾出现 `Tab · Use it` 键帽，按 Tab 把这句写进框里（prompt-roll.js 头部注释；index.html `#ideaHint`）。
   - 框为空时直接按 Generate，用的就是当前显示的那句示例（app.js `#createBtn.onclick`：“an empty box generates the prompt showing in it”）。
   - 框内左下角有三个工具按钮：`+` Upload、Record audio（麦克风）、Record MIDI（键盘）。参考素材最多 3 个，以 pill 形式显示在框顶部（`MAX_REFS = 3`）。图片和视频以缩略图 tile 显示。
   - 框底部可以拖拽调高度（`.grab`，提示 "Drag to resize"）。
2. **Generate 按钮**：全宽，`#2950ff` 蓝底，圆角 20px，上下内边距 20px。只有带视频时才显示价格。
3. **用途卡片**，2 列 4 行：Record your idea · Play with keyboard · Cover a song · Make a mashup · Sing a video/image · Sing sheet music · Create for holiday。

Idea 模式里没有歌词、时长、BPM 之类的字段。服务端用 Gemini 根据提示词和参考素材写出 lyrics、style 和 ABC，再交给音乐模型（app.js 第 2930 行附近注释）。

### A4. Custom 模式（进阶路径）

从上到下依次是（index.html `#customMode`）：

1. **来源按钮行**：`Audio`（加一首歌做 Cover 或 Mashup）和 `Songwriting Assistant`（用旋律写歌的助手）。加了音频后会出现 Audio 卡片，卡头有模式切换（cover / mashup）和 "Remove all"。
2. **Lyrics 盒**，可折叠，标题旁有 chevron。
   - placeholder 是 "Type in your lyrics here, or leave it empty for an instrumental"。**器乐不用单独的开关，空歌词就是器乐。**
   - `[Verse]` 这类段落标签会高亮：textarea 文字设为透明，叠在一层画好标签样式的 `#lyricsHl` 上面（app.js 第 770–777 行）。
   - 盒头工具：撤销/重做（⌘Z / ⇧⌘Z，只在有步可退时出现）、Done、Expand。
   - **✦ AI 写词**（`#writer`）：底部一个 pill，展开后是一行指令输入框（"Describe the lyrics, or what to change"），上面还有一排可以翻页的预设指令。AI 的改写以流式逐词写进歌词框（app.js 第 3008–3170 行）。
   - 做 Mashup 时歌词框被锁住，提示 "Lyrics will be combined from the mashup songs"，并给一个 "Write my own" 按钮。
3. **Style 盒**（`#caption`）。placeholder 是 "Describe the style of your song"。
   - **魔杖按钮**：框为空时 tooltip 是 "Surprise me with a style"（随机生成一个风格），有内容时是 "Improve the style"（用 Gemini 改写成模型最认的标签），每用一次算一步撤销（app.js 第 840–850 行注释）。
   - **风格标签行** `#stTags`，可左右翻页。框为空时整行是描边 chip，第一组 chip 同时作为 placeholder。框里有字之后 chip 变成带 `+` 的平铺样式：点一个，它就以 `, tag` 追加到文本末尾，然后淡出，剩下的左移，末尾补进一个新的。打字停顿 900ms 后，标签行按当前文本重新发牌（app.js 第 812–870 行）。
4. **Advanced 盒**，默认折叠（`cbox adv collapsed`），右上角有 "Reset all"，只在有值偏离默认时出现。里面的字段**随所选模型变化**（app.js 第 1021–1060、1148–1213 行）：
   - 两个 `acemusic` 模型：**Audio influence**（默认 60%，只在有参考时显示）、**Style influence**（默认 80%）。v1 另有 **Duration**：步进器，`−  Auto  +`，范围 30–480 秒，每步 10 秒。
   - ACE-Step v1.5 XL：Duration（10–240 秒）、Tempo（30–200，每步 5）、Time signature（2/4、3/4、4/4、6/8）、Key（24 个大小调）。每项默认都是 **Auto**，各带一个单独的复位按钮。另有 Negative styles 文本框、Upload reference audio、Thinking 开关（"Plans the whole song first: steadier, 5–15 s slower"）和 Thinking strength。Remix 模式下还有 Cover strength 和 Remix strength。
   - **没有 Seed 字段**，也没有任何 LM 或 DiT 采样参数。
5. **Song title (optional)** 输入框。
6. 底部**固定**一个 Generate（`#customDock`）。

### A5. Generate 按钮的状态

- 没有可生成的内容时，按钮是**灰色但仍可点**（`.off`），点了显示 tooltip 说明原因，比如 "Describe the style first"、"Add one more song to create a mashup"。它不弹报错（app.js `customBlocker`、`offTip`）。
- 按下时有一次闪光（`fire` 动画）。请求发出期间按钮左侧转圈，至少保持 500ms，防止闪烁（`MIN_BUSY`）。
- 积分不足时按钮显示倒计时和 "Upgrade Now"。

### A6. 进度、流式与 Library 行

- **每次生成出两首**：点击后 Library 顶部**立刻**插入两行占位（`pendingPair`），不等服务端返回。首页 FAQ 也写着 "Each generation makes two songs"（https://acemusic.ai/）。
- 行状态文案只有三种：`Composing…`（planning 或 scoring）、`Creating…`、`Failed`。注释明确写了排队状态不展示（app.js 第 3619–3624 行）。
- 标题和风格还没写出来时，位置上显示闪烁的占位条（`ph-bar`）。写出来后逐词从模糊变清晰地出现（`textArrives`，900ms）。
- 封面位在生成期间是一块 WebGL 的“色散”动态材质（`ChromaticCover`）。完成后，封面从模糊和放大状态“显影”到清晰，整行背景闪一下蓝光（`revealCover`，1100ms）。
- **边生成边听**：流开了、封面也到了，这一行才变成可播放（`liveOf`，封面最多等 3 秒）。此时时长位置显示一个小转圈。like、dislike、share 在可播放时出现，下载和分轨要等完成后才出现。
- 生成中的行**没有 ⋯ 按钮**。原因是有用户把角落里不动的三个点当成了卡住的加载图标（app.js 第 3635 行注释，2026-11-19）。
- 生成完但还没听过的歌，行前有一个小圆点。
- Library 头部依次是 Upload audio、Search、Filter、Sort，以及 Liked、Uploads 两个 chip。新歌不会自动滚动到；如果用户正停在列表下方，会浮出一个 “N new” pill（`libNew`）。

### A7. 底部播放条

- 左：封面和标题。中：上一首、播放、下一首，下面是进度条。右：其他按钮（`#pRight`）。
- 进度条**不是波形**。它有四层：track、ready、grow、fill。生成中，进度条的总长先按 3 分钟估（`LIVE_SPAN = 180`），已生成部分是实色且可拖动，未生成部分是一段向前生长的光。完成后进度条缓动到真实时长，光淡出（app.js 第 6336–6360 行）。
- 播放时条底有一团用封面主色做的柔光（`.p-glow`，透明度 .3）。

### A8. 单曲操作（⋯ 菜单 / 右键）

菜单定义在 app.js 第 4856–4995 行，顺序如下：

1. View score（没有谱的从音频识别出谱）
2. **Use in Create ▸**：As reference、As cover、Add to mashup，分隔线后是 Idea、Style & lyrics（把这首歌的输入填回 Create）
3. Get stems / View stems
4. Publish、Download、Details
5. Delete（会二次确认。删除后的 toast 带 Undo，8 秒内可撤销）

Download 会打开一个单独的窗口，可以多选。每项都带一句用途说明：MP3 "For listening and sharing"、WAV "Lossless, for mixing and mastering"、MIDI "Every part as notes, for a DAW"、MusicXML "The score, for notation software"、Sheet music（PDF）"To print or share"、Stems（`DL_OPTS`）。

### A9. 视觉风格（app.css `:root`）

- **只有暗色**（`color-scheme: dark`）。背景分 4 层：`#000`（输入框）、`#101010`（窗格）、`#1d1d1d`（悬停）、`#2c2c2c`（描边和选中）。文字纯白，placeholder 用白色 50% 透明度。
- 强调色是一种蓝：`--main #2950ff`（Generate），`--main-light #94a8ff`。完成时的行闪光是 `#698fff`。错误色是 `#ff6b7d`。
- 字体是 **Unbounded**（一款宽体几何无衬线），中文回退到 PingFang SC。正文 12px，字重 300。Library 标题 14px，字重 700。**整体字号小、字重轻。**
- 圆角很大：窗格 30px，输入盒、按钮、行都是 20px，封面 10px。间距基本是 10、20、30px 这一套。
- 动效很多：分段滑块弹簧、标签发牌、逐词浮现、封面显影、播放光晕。基本都对 `prefers-reduced-motion` 做了降级。

---

## B. 上游本地页面（ACE-Music-V1-Flash `src/web`）

来源：https://github.com/ACE-Music/ACE-Music-V1-Flash/blob/HEAD/docs/APP.md 和截图 `docs/images/app-page.png`。

### B1. 三栏加底部播放条

截图里从左到右是：**Compose**（输入）、**Library**（列表）、**Current song**（当前曲详情），播放条横贯底部。顶栏显示模型状态（绿点 Ready / Warming up）、精度（4-bit / 8-bit / BF16）、“768-frame window”、Settings、Performance profile，以及当前曲状态（Idle / Queued / Generating / Paused / Done）。

### B2. Compose 栏从上到下

1. 栏头右侧三个图标：**骰子**（随机填一个示例）、**书**（提示词库）、**书签**（把当前输入存成自己的提示词）。
2. **Reference song** 虚线投放区："Drop a library song here to cover it"。
3. **Description**，placeholder 是 "Style, arrangement, timbre…"。
4. **Lyrics**，placeholder 是 `[Verse]`，空着就是器乐。
5. 分段开关 **Audio / Score + audio / Score**，右侧是 **Streaming** 开关。
6. 可折叠的 **Advanced settings**：Seed（−1 表示随机）、Concurrency（1–4）、Target length 和 Maximum length（最多 600 秒）、BPM、Key、Time signature、DiT solver、steps、guidance、Recompute tail、LM 采样参数（带 Reset）。
7. 底行：**Generate**（蓝色宽按钮）、批量步进器 `− 1 +`、暂停（变成 Resume）、停止。

提示词库收了 200 个示例，覆盖 30 种语言，可以按文本、语言、风格筛选。每条有 **Use** 按钮，点文字则先预览歌词（APP.md “Start from an example”）。

### B3. Library 与 Current song

- Library 的控件：Upload audio、Workspace 下拉、⋯、搜索（标题、描述、歌词、seed 都能搜）、All songs 或某个播放列表、Newest / Oldest / Most liked、**List / Covers** 视图切换。列表按日期分组折叠，组头显示数量（截图）。每行有封面、标题、风格摘要、时长、👍 和 👎。
- Current song 栏：大封面、标题（可直接改名）、Seed、Download（格式可选 FLAC/MP3/WAV）、**Make a cover**、**Reuse inputs**、书签、Change artwork、“178.6 s ready to play”、Workspace 和 Playlists、**计划卡片**（BPM 167 · Key E maj · Meter 4/4 · Length 02:59 · Language）、Description（带 Copy），下面还有 Score、Regenerate from a point、Stage timings（截图和 APP.md）。
- **Score** 有三种视图：Roll（钢琴卷帘，可以拖动、删除、双击加音符）、Staff（五线谱）、ABC（文本，改完点 Apply changes）。配套按钮：Generate audio、Redo from this bar、Import .abc（APP.md “The score”）。

### B4. 播放条

上一首、播放、下一首居中。下面是**真波形**（`#waveform` canvas，src/web/player.js 头注 "a compact waveform"），可以点击跳转。右侧是 👍、👎、后退 10 秒、从头播放。

### B5. 视觉

src/web/style.css 的 `:root`：底色 `#050505`，面板 `#131313` 和 `#1f1f1f`，描边 `#2b2b2b`，信号色 `#2f5bff`，就绪绿 `#4ade80`。字体是 Avenir Next / Segoe UI / PingFang SC，正文 14px。圆角为面板 24px、卡片 16px、字段 12px。和托管站同属一个暗色加蓝强调的风格，但字更大，信息更密。

---

## C. API 参数 × 两套 UI 是否展示

API 来源：https://github.com/ACE-Music/ACE-Music-V1-Flash/blob/HEAD/docs/API.md 中的 `POST /api/sessions`。

| 参数 | 含义 | 本地页面 | 托管站 Custom（acemusic-v1） |
| --- | --- | --- | --- |
| `caption` | 描述 | Description | Style |
| `lyrics` | 歌词，空为器乐 | Lyrics | Lyrics |
| `abc` / `music` | 写谱 / 只写谱 | Audio / Score + audio / Score | 不展示（服务端决定） |
| `score` | 跟随给定 ABC | Score 编辑后 Generate audio | Sing sheet music / 参考谱 |
| `duration`, `max_duration` | 时长 | Advanced | Duration（30–480 秒） |
| `seed` | 种子 | Advanced（−1 随机） | 不展示 |
| `bpm`, `keyscale`, `timesignature` | 计划覆盖 | Advanced | 只在 ACE-Step 模型下展示 |
| `streaming` | 流式 | 开关 | 不展示（始终流式） |
| `batch`, `concurrency` | 批量与并发 | `− 1 +` / Advanced | 固定一次两首 |
| `sampling`, `sampler`, `steps`, `cfg_scale`, `redo` | 采样与 DiT | Advanced 最后一组 | 不展示 |
| `retake {seconds | abc_prefix}` | 从某点重写 | Regenerate from a point / Redo from this bar | 不展示 |

事件流 `GET /api/sessions/{id}/events` 包含这些事件：`metadata`（计划）、`abc`（部分谱）、`abc_final`、`lm_progress`、`first_pcm`、`audio`、`dit`、`decoder`。本地页面靠它们显示 “N s ready to play” 和计划卡片。

---

## 对我们桌面应用的启示

1. **器乐不加开关。** 两套 UI 都靠“空歌词就是器乐”，并且把这句话直接写进 placeholder（托管站："…or leave it empty for an instrumental"）。这和 `DESIGN.md` 的 `lyrics.empty` 一致，可以保持现状。
2. **空的 caption 框里滚动示例，按 Tab 采用，按 Generate 直接用当前那句**（prompt-roll.js）。这比骰子按钮少一步，也不需要额外的 chrome，适合我们“首屏只有一个输入框”的设计。示例来源可以用上游的 `acemusic/data/examples.json`（200 条，30 种语言）。
3. **Generate 不可用时置灰，但仍可点击并说明原因**（`offTip`），不弹错误框。在 GPUI 里，可以在按钮下方显示一行 catalog 文案。
4. **计划显示成一行等宽的数字卡片。** 本地页面把 BPM、Key、Meter、Length、Language 做成并排的小卡片，这与我们的 “plan line” 吻合。数值格式可以照抄它的 `E maj`、`4/4`、`02:59`。每项默认显示 “Auto”，点开后可以覆盖，单项可复位（托管站的 `−  Auto  +` 步进器加单项复位）。这比下拉框更适合键盘操作和小窗口。
5. **流式进度显示在播放条或 ribbon 本身上**：已生成段是实色且可拖动，未生成段是一段生长的光。总长先按估计值（3 分钟，或计划给出的 duration）占位，完成后缓动到真实长度。我们比托管站多一个信息：`metadata` 事件提前给出了计划时长，可以直接拿来当估计值，不用写死 180 秒。
6. **点下 Generate 后立刻在曲库里放一个占位条目**，标题位置用闪烁占位条，计划和标题到达后再淡入。状态文案只保留两三种（托管站是 Composing… / Creating… / Failed），不展示排队这类内部状态。生成中不放 ⋯，避免被误认成卡住的加载图标。
7. **“Reuse inputs / Use in Create” 是专业用户最常用的回路。** 两套 UI 都提供“把这首歌的 caption、歌词、设置填回输入区”。我们的曲库条目已经存了全部输入（`DESIGN.md` Library 一节），应该把它做成曲库条目上的第一个动作，和 Cover、Redo from this bar 放在一起。
8. **导出做成一个多选面板，每种格式附一句用途说明**（托管站的 `DL_OPTS`）。我们的 WAV、FLAC、MP3、ABC、MIDI、MusicXML 可以照这个做，没有谱的歌就不列谱面格式（对应 `export.audio_only`）。
9. **不要照搬两种模式。** 托管站的 Idea / Custom 是两套独立输入，靠 Gemini 补全；本地页面是三栏 DAW 式布局。两者都和 `DESIGN.md` 的“同一界面、渐进展开、单栏”冲突。可以借鉴的是它们的**折叠盒**组织方式：Lyrics、Style、Advanced 各是一个可折叠、可拖高的盒子，带自己的撤销/重做，Advanced 默认折叠。
10. **歌词里的段落标签要高亮。** 托管站用透明 textarea 叠一层高亮来渲染 `[Verse]` 等标签，帮用户写出模型认得的标签。GPUI 可以直接对文本做 span 着色。另外，按 `DESIGN.md` 的“只用一个信号色”，托管站和本地页面里那些动画（标签发牌、封面显影、播放光晕）不在我们的范围内，降低动画与 reduced-motion 的取舍也应该更保守。

**没有覆盖到的：** 托管站登录后的实际渲染效果和截图；风格标签、示例库、模型列表的真实数据；ACE-Step Gradio 界面；官方视频和社媒对界面的描述。
