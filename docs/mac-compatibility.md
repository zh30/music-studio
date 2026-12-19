# 在不同的 Mac 上运行 Music Studio

## Apple 芯片 Mac

ACE 音乐生成继续走 MLX，保留流式试听。默认写词模型按统一内存选择，与 M 系列代数无关：

- 16 GiB 及以下：Qwen3.5-2B-4bit。
- 大于 16 GiB、低于 32 GiB：Qwen3.5-4B-4bit。
- 32 GiB 及以上：Qwen3.5-9B-4bit。读取不到内存时也保留原来的 9B 默认值。

低于 32 GiB 时，程序不在打开窗口时预热内置写词模型；完成草稿后会先关闭自己启动的写词服务，再把草稿交给 ACE。下一次写词重用磁盘缓存。手动配置的本机写词服务不由 Music Studio 关闭。上述区间是写词模型的选择规则，不是整条 ACE 推理链路的最低内存承诺。

推荐使用原生 `arm64` 构建和原生 ACE 运行时。若窗口本身经 Rosetta 运行，程序仍识别 Apple 芯片，并尝试以 `arm64` 启动 ACE 和 MLX Python，因此这些运行时也须支持 `arm64`。

## Intel Mac

音乐生成使用上游 ACE C++ 后端，不依赖 MLX。需要能在该 Mac 上运行的 `acemusic` 和相应模型文件；实际可用的加速与最低系统要求由上游运行时和 GPUI 决定。可在「专业」视图直接填写描述、歌词并生成音乐。

若要使用简易视图自动写词，可连接自行运行的本机 OpenAI 兼容写词服务。例如，该服务监听在 `127.0.0.1:11434` 且提供 `qwen3.5:2b` 时：

```sh
MUSIC_STUDIO_WRITER_URL=http://127.0.0.1:11434 \
MUSIC_STUDIO_WRITER_MODEL=qwen3.5:2b \
cargo run -p studio-ui
```

`MUSIC_STUDIO_WRITER_MODEL` 也能覆盖 Apple 芯片 Mac 的自动选型。不配置外部服务时，值应为 Hugging Face 上的 MLX 模型仓库 ID。
