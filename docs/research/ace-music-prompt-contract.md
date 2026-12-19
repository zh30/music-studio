# ACE-Music-V1-Flash 的输入契约：写词 Agent 必须产出什么

调研日期：2026-12-13。用途：Simple 视图里的写词 Agent 要直接产出 ACE-Music-V1-Flash 能读的全部字段。下文每条都来自模型自己的代码、文档或内置示例，不是泛泛的“AI 写歌”经验。

## 来源

| 来源 | 位置 |
| --- | --- |
| 本机安装的 acemusic 0.1.0 Python 包 | `~/Library/Application Support/acemusic/runtime/<hash>/venv/lib/python3.13/site-packages/acemusic/` |
| 其中的 `lm/contract.py`、`lm/stages.py`、`lm/conditions.py`、`options.py` | 提示词格式、计划字段、DiT 语言、请求校验 |
| 其中的 `data/examples.json` | 200 条内置示例，也就是 ACE Music SongBench 的评测提示词 |
| 上游文档 | https://github.com/ACE-Music/ACE-Music-V1-Flash 的 `docs/PROMPTING.md`、`docs/API.md` |

## 1. 模型读到的文本

`contract.prepare_user_prompt`：

```text
# Caption
{caption 去掉首尾空白}

# Lyric
{每行去掉首尾空白的歌词}
```

- 整段在第 4,096 个字符处被截断（`[:4096]`）。固定文字占 21 个字符，所以 **caption + 歌词最多 4,075 个字符**。超出部分会从歌词结尾被静默截掉，`options.validate_options` 在 caption + 歌词超过 4,096 时直接拒绝请求。
- caption 不能为空。
- **判断是否器乐**（`is_instrumental_lyric`）：每一行去掉空白后，要么为空，要么只由 `[...]` 标签组成（可以带 `[mm:ss]` 时间戳）。满足这一条，歌词就被替换成 `[Instrumental]`。所以只写标签、不写唱词的歌词就是器乐，而且标签的顺序会被丢掉。

## 2. 计划（plan）

模型先写一段 YAML 计划，再写 ABC 和音乐 token（`stages.PLAN_FIELDS`，这是训练时的字段顺序）：

```yaml
bpm: …
caption: …        # 模型对 caption 的复述
duration: …       # 秒
keyscale: …
language: …
timesignature: …
```

请求里可以**固定**其中四项（`stages.py` 第 356 行起）：`bpm`、`keyscale`、`timesignature` 由请求给出，`duration` 由 `duration` 给出。给出的值会在模型写到那个字段时直接写进计划，之后的内容都跟着这个值走。`bpm` 是第一个字段，所以模型一开始就从 `<think>\nbpm: {值}\n` 往下写。`language` 不能固定。

各字段的取值规则：

| 字段 | 规则 | 来源 |
| --- | --- | --- |
| `bpm` | 0.08 到 300 之间的数，写进计划时整数不带小数 | `options.validate_options` |
| `keyscale` | 文本，写法和计划一致：字母、`#` 或 `♭`、空格、`major` 或 `minor`，例如 `B♭ major`、`F# minor` | `options.score_metas` 的说明，API.md |
| `timesignature` | 每小节拍数：`2`、`3`、`4`、`6`（6 表示 6/8） | API.md，上游页面 `6 → 6/8` |
| `duration` | 秒，至少 0.08，超过 600 按 600 算。不给时由计划决定，至少 30 秒 | `contract.MIN_AUTOMATIC_DURATION_SECONDS`、`MAX_DURATION_SECONDS` |
| `language` | 计划自己写。DiT 用这一行作为唱词语言，器乐用 `zxx`，计划没写时用 py3langid 在 50 种训练语言里识别 | `conditions.dit_language` |

DiT 训练过的 50 种唱词语言（`conditions.TRAINING_LANGUAGES`）：en es pt ja fr ru ko de it tr id pl th hi sv vi ar he nl zh nb uk el tl fi hu cs hr da ca ro ms fa sr pa bn af ta az sk sw zu lv te bg lt kk is ur la。

## 3. 200 条内置示例的写法（实测统计）

**caption**
- 长度：中位数 346 字符，范围 29 到 597。
- 形式：115 条是一两句完整的描述，其余是逗号分隔的标签。
- 只有 3 条不是英文，所以用英文写 caption 最稳妥（PROMPTING.md 也这样建议）。
- 写到人声的 120 条，写明是器乐的 30 条，写了 BPM 的 37 条，写了调性的 6 条，写了 3/4 或 6/8 的 0 条。

**歌词**

| 语言 | 歌曲数 | 唱词行长度中位数（P10 到 P90） | 每首唱词行数 | 每首段落标签数 | 歌词字符中位数 |
| --- | --- | --- | --- | --- | --- |
| zh | 14 | 10 字（5 到 15） | 46.5 | 12 | 1,061 |
| en | 50 | 7 个词（3 到 10） | 48.5 | 11 | 2,228 |
| ja | 10 | 18 字（6 到 33） | 46 | 12 | 1,558 |
| ko | 10 | 14 字（9 到 22） | 40 | 10.5 | 1,075 |

- 段落标签一共 2,189 个，其中 1,853 个（85%）在破折号后带编曲说明，例如 `[Chorus - Full Band, Gang Harmonies]`。中文歌的标签和说明也都用英文。
- 最常用的标签：Chorus 404 次，Outro 180，Intro 161，Verse 1 161，Verse 2 154，Pre-Chorus 144，Bridge 142，Guitar Solo 86，Instrumental Break 35，Post-Chorus 26，Breakdown 23，Final Chorus 14。
- 中文唱词行几乎不用句末标点（659 行里只有 3 行有），句中换气用空格（171 行）。
- 408 行用括号写和声或垫唱，例如 `(不停下)`。
- 40 条器乐示例都只有 6 到 10 个带说明的标签，没有唱词。

## 4. 写词 Agent 因此做了什么

**系统提示词**（`crates/studio-core/src/writer.rs` 的 `SYSTEM_PROMPT`）要求 Agent 按顺序给出这些字段：

`TITLE`、`STYLE`（即 caption）、`LANGUAGE`、`BPM`、`METRE`、`KEY`、`LENGTH`、`LYRICS`。

规则全部对应上面的事实：
- caption 写英文，200 到 500 字符，内容按效果从强到弱排：体裁、人声、乐器、情绪和能量走向、制作。不写艺人名，不写相互矛盾的描述，速度、调性和拍号不写在 caption 里，因为它们作为数值固定。
- KEY 只能从 20 个调里选，拼写和计划完全一致。
- 段落标签用英文并带编曲说明。副歌每次出现都完整写出。中文每行 6 到 14 字，用空格换气，句末不加标点。
- 器乐只写 6 到 10 个标签。
- caption 和歌词合计不超过 3,800 字符。

**参考示例**：推理进程用 `acemusic examples --json` 读入 200 条示例。第一次提需求时，按需求的语言（或者是不是器乐）和体裁词挑出最接近的一条，附在系统提示词后面，让 Agent 照这条的格式写，不照抄内容（`pick_reference`、`with_reference`）。

**需求意图**（`intent`）：从用户原话判断两件不能出错的事，作为一行说明附在发给 Agent 的需求后面：
- 是否器乐：比如“不要人声”“纯音乐”“no vocals”“lo-fi beats”“背景音乐”。
- 歌词语言：需求里点名的语言优先（“用英文”“Japanese”）。其次看文字：中文、日文、韩文按字形判断；英文需求至少要出现两个常见英文虚词才算，否则交给计划自己决定。

**写完后的校验和修正**（`finish_for`）：
- 需求是器乐时，删掉所有唱词行，只保留段落标签；语言设为 `zxx`，caption 补上 instrumental，句子式的 caption 补成一句，标签式的补成一个标签。
- 有唱词时，语言按歌词实际用的文字来定，不信 Agent 自己填的那一项。caption 里自称“instrumental”的说法删掉，但“instrumental break”这类段落说明保留。
- 歌词去掉编号、emoji、引号、Markdown 和代码块。中文行去掉句末标点，句中逗号换成空格。忘了加方括号的段落名（`Verse 1:`、`(Chorus)`）补上方括号。段落之间空一行。
- 行首的歌手名（`Male:`、`女：`）删掉，因为模型会把它唱出来。单独成行的括号说明（`(Fade out)`、`(Voice: Solo Male)`）整行删掉。`(La la la - Breathless Vocalization)` 只保留唱的部分 `(La la la)`。
- caption 里的 “95 BPM” 这类写法删掉，避免和固定的 BPM 冲突。
- 调性统一成计划的拼写：`Bb maj` 变成 `B♭ major`，`F#m` 变成 `F# minor`。拍号只接受 2、3、4、6，`6/8` 记为 6，`12/8` 记为 4。BPM 限制在 40 到 220。语言必须在 50 种训练语言里，否则不填。
- **时长默认交给计划。** PROMPTING.md 写明，不给 duration 时，计划会按歌词量定长度，这是模型训练时的做法。只有用户要求了长度，才传 duration。这时如果给定时长不到需要时长的 75%（歌词会唱得很赶），改用需要的时长；超过两倍（会留下很长的空白器乐），改成需要时长的 1.5 倍。需要时长按每行唱词约两小节（3.5 到 5 秒）、每个没有唱词的段落约八小节估算。
- caption 和歌词合计超过 4,075 字符时，从结尾按整段删减歌词。

**语言不对时重写一次**：需求要中文而歌词写成了英文（或者反过来），这种错清洗修不了。推理进程会把 Agent 的草稿和一句说明发回去，让它重写一次（`needs_rewrite`）。

**交给模型**：caption、歌词、`bpm`、`keyscale`、`timesignature` 全部写进请求，`duration` 只在用户要求了长度时才传，`abc` 保持开启。专业视图里能看到并修改这些值。

## 用真实模型验证（Qwen3.5-9B-4bit，M2 Max）

同样 6 条需求，跑了两轮。第一轮只靠提示词，第二轮加上了上面的意图判断和校验修正。

| 需求 | 第一轮 | 第二轮 |
| --- | --- | --- |
| 给妈妈的生日歌（妈妈叫王丽） | 中文，用上了名字，时长 210 秒 | 中文，副歌用上了名字，时长交给计划 |
| 下雨夜的钢琴曲，不要人声 | **写了中文唱词**（违背“不要人声”） | 10 个带说明的标签，没有唱词，`zxx`，caption 写明 instrumental |
| 带女声说唱的健身曲 | 英文，128 BPM | 英文，128 BPM，A minor |
| 离开家乡的民谣 | **英文歌词**，语言却标成 `zh`，时长 384 秒 | 中文，72 BPM，时长交给计划 |
| 婚礼第一支舞，男女对唱 | **英文歌词**，行首有 `Male:`，有 `(Voice: …)` 这类说明，时长 387 秒 | 中文，对唱写在标签的说明里 |
| 学习时听的 Lo-fi | 有唱词 | 第一次修正后成了中文唱词；改进意图判断后成为器乐，85 BPM，F minor |

速度：第一个字出来要 3.5 到 4.5 秒，整份草稿 8.6 到 22 秒（英文长歌词最慢）。冷启动加载 7 秒。这段时间加在“按下创作”到“听到第一段音频”之前。

## 尚未验证

- `Qwen3.6-35B-A3B-4bit`（20 GB）还没下载完，没法比较质量和速度。
- 固定 BPM、调性、拍号相比让计划自己决定，是否会让歌更好听或更差。这需要同一需求两种做法各生成几首来比较。
