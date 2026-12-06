# Voice

Voice 是一款 Windows 本地语音输入工具。按快捷键开始听写，识别结果直接输入当前应用。下载模型后可离线使用，无需账号。

- 支持 Whisper、X-ASR、SenseVoice 和 Fun-ASR。X-ASR 流式版可在录音期间分段上屏。
- 支持自定义快捷键、托盘运行和跟随系统深浅色模式。

## 安装

从 [GitHub Releases](https://github.com/Mirikawww/Voice/releases/latest) 下载 Windows 10/11 x64 安装包。打开 Voice，在设置里下载并启用模型。默认按 `Ctrl+F9` 开始或结束听写。

安装时可勾选「开机自启动」，也可在 Voice 设置中开关。开启后，Voice 会在登录 Windows 时直接进入托盘。

## 构建

安装 Rust MSVC 工具链、Visual Studio 2022 C++ Build Tools、含 `fxc.exe` 的 Windows SDK 和 NSIS 3，运行 `powershell -ExecutionPolicy Bypass -File .\Build.ps1`。构建脚本会下载并校验所需语音运行时，安装包输出到 `dist/`。

运行离线转写测试时，将 [Whisper Tiny Q5_1 模型](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny-q5_1.bin) 放到 `Tinglu/models/ggml-tiny-q5_1.bin`，再运行 `cargo test --release --locked`。

## 许可

Voice 源码采用 [MIT 许可](LICENSE)。第三方组件及模型的许可和声明见 [Tinglu/licenses](Tinglu/licenses/)。语音输入交互参考 [水杉记言](https://github.com/metasequoiaime/MetasequoiaVoiceInput)。
