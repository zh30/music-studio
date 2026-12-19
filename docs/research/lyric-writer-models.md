# 写词模型选型（MLX，本机 M2 Max 64 GB）

调研日期：2026-12-13。用途：Simple 视图里的 Agent，把一句需求写成 ACE-Music 读得懂的风格描述和带段落标签的歌词（规则见上游 `docs/PROMPTING.md`）。

## 本机条件

- Apple M2 Max，64 GB 统一内存。
- ACE-Music-V1-Flash 的模型文件 13 GB（`~/.local/share/acemusic/models`），MLX 4-bit。写词模型要和它同时常驻。
- acemusic 自带的 Python 环境里已有 `mlx-lm 0.32.2`（PyPI 最新版），支持 `qwen3_5`、`qwen3_5_moe`、`gemma4` 架构，并带 `mlx_lm server`（OpenAI 兼容接口）。所以不用再装第二套运行时。
- 网络实测只有 0.6–3 MB/s（huggingface.co 和 hf-mirror.com 相近，多连接也不更快）。下载量是首次使用的主要等待。

## 候选（mlx-community，数据来自 Hugging Face API）

| 模型 | 文件大小 | 结构 | 许可 | 每个 token 读取的权重 | 判断 |
| --- | --- | --- | --- | --- | --- |
| `Qwen3.5-9B-4bit` | 6.0 GB | 稠密 9.4B | Apache-2.0 | 约 4.7 GB | **当前默认。** 下载最小，中文和英文都好，和 ACE 一起只占约 19 GB |
| `Qwen3.6-35B-A3B-4bit` | 20.4 GB | MoE 35B，激活约 3B | Apache-2.0 | 约 1.5–2 GB | **质量升级首选。** 激活参数少，解码应比 9B 还快，写作质量更高；代价是 20 GB 下载和内存 |
| `Qwen3.8-27B-4bit` | 16.1 GB | 稠密 27B | Apache-2.0 | 约 16 GB | 质量最好，但每个 token 要读全部权重，M2 Max 上预计每秒十几到二十几个 token，一首歌词要 20–30 秒，拖慢首个音频 |
| `gemma-4-31b-it-4bit` | 18.4 GB | 稠密 31B | Apache-2.0 | 约 18 GB | 同上，且中文歌词不如 Qwen 系列 |
| `Qwen3.8-Flash-Next-4bit` | 111.5 GB | 177B | — | — | 太大 |
| `GLM-5.3-Flash-4bit` | 204 GB | 348B | MIT | — | 太大 |

“每个 token 读取的权重”是按 4-bit 估算的。Apple 芯片上解码速度主要受内存带宽限制，这一列决定了写词速度。**这些速度都是估算，还没在本机测过。**

## 为什么先用 9B，再测 35B-A3B

性能是这个产品的第一指标：从按下“创作”到听见第一段音频。写词这一步直接加在前面。

- 9B 下载最快（在当前网速下约 1–2 小时，35B-A3B 约 6 小时），普通用户第一次就能用上。
- 35B-A3B 激活参数只有约 3B，理论上解码比 9B 更快，质量也更好。这台 64 GB 的机器内存放得下。如果实测证实，它应该成为这台机器的默认。
- 27B 和 31B 稠密模型质量好，但写词时间会让首个音频明显变晚，不选。

## 待测

`Qwen3.5-9B-4bit` 和 `Qwen3.6-35B-A3B-4bit` 正在下载。下载完成后要在本机测：

1. 冷启动加载时间。
2. 写一首三分钟歌词（约 400–600 token）的耗时和每秒 token 数。
3. 同样的 6 条示例需求（中英文各半），看歌词是否押韵、段落标签是否齐全、风格描述是否具体。
4. 写词模型常驻时，ACE 首个音频的时间有没有变慢。

测完后更新本文件和 `crates/studio-infer/src/writer.rs` 里的 `DEFAULT_MODEL`。

## 换模型

不改代码就能换：

- `MUSIC_STUDIO_WRITER_MODEL=mlx-community/Qwen3.6-35B-A3B-4bit`：换 MLX 模型。
- `MUSIC_STUDIO_WRITER_URL=http://127.0.0.1:11434`：改用本机任何 OpenAI 兼容服务（Ollama、LM Studio），这时不启动 mlx-lm。只接受本机地址。
