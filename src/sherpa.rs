use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use crate::{
    models::{Engine, Model},
    native::short_path,
};

pub fn command(
    runtime: &Path,
    model: &Model,
    path: &Path,
    lang: &str,
    threads: usize,
    wav: &Path,
) -> io::Result<Command> {
    let mut command = Command::new(runtime.join("sherpa-onnx-offline.exe"));
    command
        .current_dir(path)
        .arg(format!("--num-threads={threads}"));
    match model.engine {
        Engine::XAsrOffline => {
            command.args([
                "--encoder=encoder-epoch-99-avg-1.int8.onnx",
                "--decoder=decoder-epoch-99-avg-1.onnx",
                "--joiner=joiner-epoch-99-avg-1.int8.onnx",
                "--tokens=tokens.txt",
                "--model-type=transducer",
            ]);
        }
        Engine::SenseVoice => {
            command
                .args([
                    "--sense-voice-model=model.int8.onnx",
                    "--tokens=tokens.txt",
                    "--sense-voice-use-itn=true",
                ])
                .arg(format!("--sense-voice-language={lang}"));
        }
        Engine::FunAsrNano => {
            // The model's prompt uses Chinese language names.
            let language = match lang {
                "zh" => "中文",
                "en" => "英文",
                _ => "",
            };
            command
                .args([
                    "--funasr-nano-encoder-adaptor=encoder_adaptor.int8.onnx",
                    "--funasr-nano-llm=llm.int8.onnx",
                    "--funasr-nano-embedding=embedding.int8.onnx",
                    "--funasr-nano-tokenizer=Qwen3-0.6B",
                    "--funasr-nano-temperature=0",
                ])
                .arg(format!("--funasr-nano-language={language}"));
        }
        Engine::Whisper | Engine::XAsrStreaming => {
            return Err(io::Error::other("invalid offline Sherpa model"));
        }
    }
    // Paths interpreted by the CLI are UTF-8. The Windows process and working
    // directory use native paths; pass a short WAV path where available.
    command.arg(short_path(wav));
    Ok(command)
}

pub fn output(command: &mut Command, result: PathBuf) -> io::Result<()> {
    command
        .stdout(Stdio::from(fs::File::create(result)?))
        .stderr(Stdio::null());
    Ok(())
}

pub fn text(output: &str) -> io::Result<String> {
    output
        .lines()
        .rev()
        .find_map(|line| {
            let json: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
            json.get("text")?.as_str().map(str::to_owned)
        })
        .ok_or_else(|| io::Error::other("本地识别引擎未返回转写结果"))
}
