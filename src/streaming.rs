use std::{
    ffi::{CStr, CString, c_char, c_void},
    io::{self, BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

use libloading::os::windows::{
    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, Library,
};

use crate::voice::RATE;

const WORKER_ARG: &str = "--x-asr-stream-worker";

pub struct Stream {
    child: Child,
    input: Option<Sender<Vec<u8>>>,
    output: Receiver<io::Result<String>>,
    finished: Option<Instant>,
    drained: Option<Instant>,
}

impl Stream {
    pub fn start(model: &Path) -> io::Result<Self> {
        let exe = std::env::current_exe()?;
        Self::spawn(&exe, model)
    }

    fn spawn(exe: &Path, model: &Path) -> io::Result<Self> {
        let mut child = Command::new(exe)
            .arg(WORKER_ARG)
            .arg(model)
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();

        let (input, audio) = mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            for bytes in audio {
                if stdin.write_all(&bytes).is_err() {
                    break;
                }
            }
        });
        let (results, output) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let result = line.and_then(|line| {
                    serde_json::from_str::<String>(&line).map_err(io::Error::other)
                });
                if results.send(result).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            input: Some(input),
            output,
            finished: None,
            drained: None,
        })
    }

    pub fn push(&self, samples: &[i16]) -> Result<(), String> {
        if let Some(input) = &self.input {
            if !samples.is_empty() {
                let bytes = samples
                    .iter()
                    .flat_map(|sample| sample.to_le_bytes())
                    .collect();
                input
                    .send(bytes)
                    .map_err(|_| "X-ASR 流式识别进程已停止。".to_owned())?;
            }
        }
        Ok(())
    }

    pub fn finish(&mut self) {
        self.input.take();
        self.finished = Some(Instant::now());
    }

    pub fn poll(&mut self) -> Result<(Vec<String>, bool), String> {
        let mut segments = Vec::new();
        let closed = loop {
            match self.output.try_recv() {
                Ok(Ok(text)) => segments.push(text),
                Ok(Err(error)) => return Err(format!("X-ASR 流式结果无法读取：{error}")),
                Err(mpsc::TryRecvError::Empty) => break false,
                Err(mpsc::TryRecvError::Disconnected) => break true,
            }
        };
        let status = self.child.try_wait().map_err(|error| error.to_string())?;
        if let Some(status) = status {
            if !status.success() || self.finished.is_none() {
                return Err(format!("X-ASR 流式识别已停止（{status}）。"));
            }
        }
        let done = closed && status.is_some();
        if done {
            self.drained.get_or_insert_with(Instant::now);
        }
        if !done
            && self
                .finished
                .is_some_and(|time| time.elapsed() > Duration::from_secs(30))
        {
            return Err("X-ASR 流式识别收尾超时。".into());
        }
        Ok((segments, done))
    }

    pub fn waiting_for_key_release(&self) -> bool {
        self.drained
            .is_some_and(|time| time.elapsed() < Duration::from_millis(500))
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.input.take();
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

pub fn worker_exit_code() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(WORKER_ARG.as_ref()) {
        return None;
    }
    let result = args
        .next()
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("missing model path"))
        .and_then(|model| {
            let exe = std::env::current_exe()?;
            let runtime = exe.with_file_name("sherpa");
            run(&runtime, &model, io::stdin().lock(), io::stdout().lock())
        });
    Some(if result.is_ok() { 0 } else { 1 })
}

fn run(
    runtime: &Path,
    model: &Path,
    mut input: impl Read,
    mut output: impl Write,
) -> io::Result<()> {
    let recognizer = Recognizer::open(runtime, model)?;
    let mut pcm = [0; RATE * 40 / 1000 * 2];
    let mut used = 0;
    recognizer.accept(&vec![0.; RATE / 2]);
    loop {
        let count = input.read(&mut pcm[used..])?;
        used += count;
        if used == pcm.len() || count == 0 {
            if used != 0 {
                let samples: Vec<f32> = pcm[..used]
                    .chunks_exact(2)
                    .map(|bytes| f32::from(i16::from_le_bytes([bytes[0], bytes[1]])) / 32768.)
                    .collect();
                recognizer.accept(&samples);
                used = 0;
            }
            if count == 0 {
                recognizer.accept(&vec![0.; RATE * 8 / 10]);
                unsafe { (recognizer.api.finish)(recognizer.stream) };
            }
            recognizer.decode();
            if count == 0
                || unsafe { (recognizer.api.endpoint)(recognizer.recognizer, recognizer.stream) }
                    != 0
            {
                let text = recognizer.text()?;
                if !text.trim().is_empty() {
                    serde_json::to_writer(&mut output, text.trim()).map_err(io::Error::other)?;
                    output.write_all(b"\n")?;
                    output.flush()?;
                }
                if count != 0 {
                    unsafe { (recognizer.api.reset)(recognizer.recognizer, recognizer.stream) };
                }
            }
        }
        if count == 0 {
            return Ok(());
        }
    }
}

// Streaming subset of upstream sherpa-onnx/c-api/c-api.h, pinned to 1.13.8.
type Handle = *const c_void;
type Text = *const c_char;
#[repr(C)]
struct OnlineModelConfig {
    transducer: [Text; 3],
    paraformer: [Text; 2],
    zipformer2_ctc: Text,
    tokens: Text,
    threads: i32,
    provider: Text,
    debug: i32,
    model_type: Text,
    modeling_unit: Text,
    bpe_vocab: Text,
    tokens_buf: Text,
    tokens_buf_size: i32,
    nemo_ctc: Text,
    t_one_ctc: Text,
}
#[repr(C)]
struct CtcFstDecoderConfig {
    graph: Text,
    max_active: i32,
}
#[repr(C)]
struct OnlineConfig {
    sample_rate: i32,
    feature_dim: i32,
    model: OnlineModelConfig,
    decoding_method: Text,
    max_active_paths: i32,
    enable_endpoint: i32,
    trailing_silence_1: f32,
    trailing_silence_2: f32,
    min_utterance: f32,
    hotwords_file: Text,
    hotwords_score: f32,
    ctc_fst_decoder: CtcFstDecoderConfig,
    rule_fsts: Text,
    rule_fars: Text,
    blank_penalty: f32,
    hotwords_buf: Text,
    hotwords_buf_size: i32,
    homophone_replacer: [Text; 3],
}

struct Api {
    create: unsafe extern "C" fn(*const OnlineConfig) -> Handle,
    destroy: unsafe extern "C" fn(Handle),
    stream: unsafe extern "C" fn(Handle) -> Handle,
    destroy_stream: unsafe extern "C" fn(Handle),
    accept: unsafe extern "C" fn(Handle, i32, *const f32, i32),
    ready: unsafe extern "C" fn(Handle, Handle) -> i32,
    decode: unsafe extern "C" fn(Handle, Handle),
    result: unsafe extern "C" fn(Handle, Handle) -> Text,
    destroy_result: unsafe extern "C" fn(Text),
    finish: unsafe extern "C" fn(Handle),
    endpoint: unsafe extern "C" fn(Handle, Handle) -> i32,
    reset: unsafe extern "C" fn(Handle, Handle),
    _library: Library,
}

impl Api {
    fn open(runtime: &Path) -> io::Result<Self> {
        let library = unsafe {
            Library::load_with_flags(
                runtime.join("sherpa-onnx-c-api.dll"),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
            )
        }
        .map_err(io::Error::other)?;
        fn symbol<T: Copy>(library: &Library, name: &[u8]) -> io::Result<T> {
            unsafe { library.get::<T>(name) }
                .map(|symbol| *symbol)
                .map_err(io::Error::other)
        }
        Ok(Self {
            create: symbol(&library, b"SherpaOnnxCreateOnlineRecognizer")?,
            destroy: symbol(&library, b"SherpaOnnxDestroyOnlineRecognizer")?,
            stream: symbol(&library, b"SherpaOnnxCreateOnlineStream")?,
            destroy_stream: symbol(&library, b"SherpaOnnxDestroyOnlineStream")?,
            accept: symbol(&library, b"SherpaOnnxOnlineStreamAcceptWaveform")?,
            ready: symbol(&library, b"SherpaOnnxIsOnlineStreamReady")?,
            decode: symbol(&library, b"SherpaOnnxDecodeOnlineStream")?,
            result: symbol(&library, b"SherpaOnnxGetOnlineStreamResultAsJson")?,
            destroy_result: symbol(&library, b"SherpaOnnxDestroyOnlineStreamResultJson")?,
            finish: symbol(&library, b"SherpaOnnxOnlineStreamInputFinished")?,
            endpoint: symbol(&library, b"SherpaOnnxOnlineStreamIsEndpoint")?,
            reset: symbol(&library, b"SherpaOnnxOnlineStreamReset")?,
            _library: library,
        })
    }
}

struct Recognizer {
    api: Api,
    recognizer: Handle,
    stream: Handle,
}

impl Recognizer {
    fn open(runtime: &Path, model: &Path) -> io::Result<Self> {
        let api = Api::open(runtime)?;
        let model_file = |name| {
            CString::new(model.join(name).to_string_lossy().as_bytes()).map_err(io::Error::other)
        };
        let encoder = model_file("encoder.int8.onnx")?;
        let decoder = model_file("decoder.onnx")?;
        let joiner = model_file("joiner.int8.onnx")?;
        let tokens = model_file("tokens.txt")?;
        // All omitted fields use the upstream zero-initialized defaults.
        let mut config: OnlineConfig = unsafe { std::mem::zeroed() };
        config.sample_rate = RATE as i32;
        config.feature_dim = 80;
        config.model.transducer = [encoder.as_ptr(), decoder.as_ptr(), joiner.as_ptr()];
        config.model.tokens = tokens.as_ptr();
        config.model.provider = c"cpu".as_ptr();
        config.model.model_type = c"zipformer2".as_ptr();
        config.model.threads =
            std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 4)) as i32;
        config.decoding_method = c"greedy_search".as_ptr();
        config.enable_endpoint = 1;
        config.trailing_silence_1 = 4.0;
        config.trailing_silence_2 = 0.65;
        config.min_utterance = 30.0;
        let recognizer = unsafe { (api.create)(&config) };
        if recognizer.is_null() {
            return Err(io::Error::other("could not create the X-ASR recognizer"));
        }
        let stream = unsafe { (api.stream)(recognizer) };
        if stream.is_null() {
            unsafe { (api.destroy)(recognizer) };
            return Err(io::Error::other("could not create the X-ASR stream"));
        }
        Ok(Self {
            api,
            recognizer,
            stream,
        })
    }

    fn accept(&self, samples: &[f32]) {
        unsafe {
            (self.api.accept)(
                self.stream,
                RATE as i32,
                samples.as_ptr(),
                samples.len() as i32,
            )
        };
    }

    fn decode(&self) {
        unsafe {
            while (self.api.ready)(self.recognizer, self.stream) != 0 {
                (self.api.decode)(self.recognizer, self.stream);
            }
        }
    }

    fn text(&self) -> io::Result<String> {
        unsafe {
            let result = (self.api.result)(self.recognizer, self.stream);
            if result.is_null() {
                return Err(io::Error::other("no X-ASR stream result"));
            }
            let text = CStr::from_ptr(result)
                .to_str()
                .map_err(io::Error::other)
                .and_then(crate::sherpa::text);
            (self.api.destroy_result)(result);
            text
        }
    }
}

impl Drop for Recognizer {
    fn drop(&mut self) {
        unsafe {
            (self.api.destroy_stream)(self.stream);
            (self.api.destroy)(self.recognizer);
        }
    }
}
