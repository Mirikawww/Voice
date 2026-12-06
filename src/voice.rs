use crate::waveform::Waveform;
use std::{
    cell::UnsafeCell,
    fs, io,
    mem::size_of,
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows_sys::Win32::Media::{Audio::*, MM_WIM_DATA};

pub const RATE: usize = 16000;
pub const LIMIT: Duration = Duration::from_secs(30);
// Short buffers let the meter read completed audio without touching memory
// still owned by the recording device.
const CHUNK_SAMPLES: usize = RATE * 40 / 1000;
const BUFFER_COUNT: usize = 25;
const HEADER_SIZE: u32 = size_of::<WAVEHDR>() as u32;
const MAX_SAMPLES: usize = RATE * LIMIT.as_secs() as usize;

struct InputBuffer {
    header: Box<UnsafeCell<WAVEHDR>>,
    samples: Box<UnsafeCell<[i16; CHUNK_SAMPLES]>>,
    ready: Box<AtomicBool>,
    prepared: bool,
}

impl InputBuffer {
    fn new() -> Self {
        let samples = Box::new(UnsafeCell::new([0; CHUNK_SAMPLES]));
        let ready = Box::new(AtomicBool::new(false));
        let header = Box::new(UnsafeCell::new(WAVEHDR {
            lpData: samples.get().cast(),
            dwBufferLength: (CHUNK_SAMPLES * size_of::<i16>()) as u32,
            dwUser: (&*ready as *const AtomicBool) as usize,
            ..Default::default()
        }));
        Self {
            header,
            samples,
            ready,
            prepared: false,
        }
    }

    fn samples(&self) -> &[i16] {
        // Only called after Acquire observes the completion callback. The
        // buffer is not submitted back to WinMM until the slice is consumed.
        unsafe {
            let count = ((*self.header.get()).dwBytesRecorded as usize / size_of::<i16>())
                .min(CHUNK_SAMPLES);
            &(&*self.samples.get())[..count]
        }
    }
}

unsafe extern "system" fn input_callback(
    _: HWAVEIN,
    message: u32,
    _: usize,
    header: usize,
    _: usize,
) {
    if message == MM_WIM_DATA {
        let ready = unsafe { (*(header as *const WAVEHDR)).dwUser as *const AtomicBool };
        unsafe { (*ready).store(true, Ordering::Release) };
    }
}

pub struct Recording {
    device: HWAVEIN,
    buffers: Vec<InputBuffer>,
    next: usize,
    samples: Vec<i16>,
    waveform: Waveform,
    waveform_updated: Instant,
    pub start: Instant,
}
fn check(code: u32) -> Result<(), String> {
    if code == 0 {
        return Ok(());
    }
    let mut msg = [0; 256];
    unsafe { waveInGetErrorTextW(code, msg.as_mut_ptr(), msg.len() as u32) };
    Err(format!(
        "请检查默认麦克风及录音权限。{}",
        String::from_utf16_lossy(&msg[..msg.iter().position(|&x| x == 0).unwrap_or(msg.len())])
    ))
}
impl Recording {
    pub fn start() -> Result<Self, String> {
        let format = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 1,
            nSamplesPerSec: RATE as u32,
            nAvgBytesPerSec: (RATE * size_of::<i16>()) as u32,
            nBlockAlign: size_of::<i16>() as u16,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut recording = Self {
            device: std::ptr::null_mut(),
            buffers: (0..BUFFER_COUNT).map(|_| InputBuffer::new()).collect(),
            next: 0,
            samples: Vec::with_capacity(MAX_SAMPLES),
            waveform: Waveform::default(),
            waveform_updated: Instant::now(),
            start: Instant::now(),
        };
        unsafe {
            check(waveInOpen(
                &mut recording.device,
                u32::MAX,
                &format,
                input_callback as *const () as usize,
                0,
                CALLBACK_FUNCTION,
            ))?;
            for buffer in &mut recording.buffers {
                check(waveInPrepareHeader(
                    recording.device,
                    buffer.header.get(),
                    HEADER_SIZE,
                ))?;
                buffer.prepared = true;
                check(waveInAddBuffer(
                    recording.device,
                    buffer.header.get(),
                    HEADER_SIZE,
                ))?;
            }
            check(waveInStart(recording.device))?;
        }
        recording.start = Instant::now();
        Ok(recording)
    }

    fn collect(&mut self, requeue: bool) -> Result<(), String> {
        // Limit each pass to the buffers already in flight; a busy capture
        // cannot keep the UI thread in this loop indefinitely.
        for _ in 0..self.buffers.len() {
            let buffer = &self.buffers[self.next];
            if !buffer.ready.load(Ordering::Acquire) {
                break;
            }
            buffer.ready.store(false, Ordering::Relaxed);
            let remaining = MAX_SAMPLES - self.samples.len();
            let samples = buffer.samples();
            self.samples
                .extend_from_slice(&samples[..samples.len().min(remaining)]);
            if requeue {
                unsafe {
                    check(waveInAddBuffer(
                        self.device,
                        buffer.header.get(),
                        HEADER_SIZE,
                    ))?;
                }
            }
            self.next = (self.next + 1) % self.buffers.len();
        }
        Ok(())
    }

    pub fn capture(&mut self) -> Result<(Waveform, &[i16]), String> {
        let previous = self.samples.len();
        self.collect(true)?;
        if self.samples.len() != previous {
            self.waveform = Waveform::from_samples(&self.samples, RATE / 100);
            self.waveform_updated = Instant::now();
        } else if self.waveform_updated.elapsed() >= Duration::from_millis(80) {
            self.waveform = Waveform::default();
        }
        Ok((self.waveform, &self.samples[previous..]))
    }

    pub fn finish(&mut self) -> Result<&[i16], String> {
        let previous = self.samples.len();
        unsafe { check(waveInReset(self.device))? };
        self.collect(false)?;
        self.close();
        Ok(&self.samples[previous..])
    }

    pub fn save(mut self, path: &Path) -> Result<(), String> {
        self.finish()?;
        let audio = &self.samples;
        if audio.len() < RATE / 5 {
            return Err("录音太短，请再说一次。".into());
        }
        if !audio.iter().any(|v| v.unsigned_abs() > 64) {
            return Err("没有收到声音，请检查麦克风。".into());
        }
        let mut wav = hound::WavWriter::create(
            path,
            hound::WavSpec {
                channels: 1,
                sample_rate: RATE as u32,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .map_err(|e| e.to_string())?;
        for &sample in audio {
            wav.write_sample(sample).map_err(|e| e.to_string())?;
        }
        wav.finalize().map_err(|e| e.to_string())
    }

    fn close(&mut self) {
        if self.device.is_null() {
            return;
        }
        unsafe {
            if waveInReset(self.device) == 0 {
                for buffer in &mut self.buffers {
                    if buffer.prepared
                        && waveInUnprepareHeader(self.device, buffer.header.get(), HEADER_SIZE) == 0
                    {
                        buffer.prepared = false;
                    }
                }
            }
            if waveInClose(self.device) != 0 {
                // If the driver refuses to release the device, it may still
                // own the buffers and call back. Their addresses must remain valid.
                std::mem::forget(std::mem::take(&mut self.buffers));
            }
        }
        self.device = std::ptr::null_mut();
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        self.close();
    }
}

pub struct Decode {
    child: Child,
    dir: tempfile::TempDir,
    start: Instant,
    sherpa: bool,
}
impl Decode {
    pub fn start(
        root: &Path,
        model: &Path,
        lang: &str,
        dir: tempfile::TempDir,
    ) -> io::Result<Self> {
        let threads = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 4));
        let model_info = crate::models::by_path(model)
            .filter(|model| model.engine != crate::models::Engine::Whisper);
        let mut command = if let Some(info) = model_info {
            let mut command = crate::sherpa::command(
                &root.join("sherpa"),
                info,
                model,
                lang,
                threads,
                &dir.path().join("input.wav"),
            )?;
            crate::sherpa::output(&mut command, dir.path().join("result.txt"))?;
            command.env(
                "PATH",
                std::env::join_paths(std::iter::once(root.join("engine")).chain(
                    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
                ))
                .map_err(io::Error::other)?,
            );
            command
        } else {
            let mut command = Command::new(root.join("engine/whisper-cli.exe"));
            command
                .current_dir(dir.path())
                .arg("-m")
                .arg(crate::native::short_path(model))
                .args([
                    "-f",
                    "input.wav",
                    "-of",
                    "result",
                    "-l",
                    lang,
                    "-t",
                    &threads.to_string(),
                    "-ng",
                    "-nt",
                    "-otxt",
                    "-bs",
                    "1",
                    "-bo",
                    "1",
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            command
        };
        let child = command
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .spawn()?;
        Ok(Self {
            child,
            dir,
            start: Instant::now(),
            sherpa: model_info.is_some(),
        })
    }
    pub fn poll(&mut self) -> Result<Option<String>, String> {
        match self.child.try_wait().map_err(|e| e.to_string())? {
            None if self.start.elapsed() > Duration::from_secs(180) => {
                Err("识别超时，请缩短录音或换用较小模型。".into())
            }
            None => Ok(None),
            Some(code) if !code.success() => Err(format!("识别引擎退出（{code}），请检查模型。")),
            Some(_) => {
                let result = fs::read_to_string(self.dir.path().join("result.txt"))
                    .map_err(|e| e.to_string())?;
                let result = if self.sherpa {
                    crate::sherpa::text(&result).map_err(|err| err.to_string())?
                } else {
                    result
                };
                let text = result.split_whitespace().collect::<Vec<_>>().join(" ");
                if text.is_empty()
                    || matches!(
                        text.to_ascii_lowercase().as_str(),
                        "[blank_audio]" | "[silence]" | "(silence)"
                    )
                {
                    Err("未识别到语音，请再试一次。".into())
                } else {
                    Ok(Some(text))
                }
            }
        }
    }
}
impl Drop for Decode {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a Windows audio input device"]
    fn microphone_buffers_arrive_during_recording() {
        let mut recording = Recording::start().unwrap();
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(45));
            recording.capture().unwrap();
        }
        assert!(recording.samples.len() >= RATE / 4);
        let before_reset = recording.samples.len();
        check(unsafe { waveInReset(recording.device) }).unwrap();
        recording.collect(false).unwrap();
        assert!(recording.samples.len() >= before_reset);
        println!(
            "Received {} PCM samples before releasing the microphone",
            recording.samples.len()
        );
    }
    #[test]
    fn local_decode_reads_real_speech_and_cleans_up() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = repo.join("Tinglu");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_owned();
        fs::copy(repo.join("verify/jfk.wav"), path.join("input.wav")).unwrap();
        let mut job =
            Decode::start(&root, &root.join("models/ggml-tiny-q5_1.bin"), "en", dir).unwrap();
        let text = loop {
            if let Some(t) = job.poll().unwrap() {
                break t;
            }
            std::thread::sleep(Duration::from_millis(50))
        };
        println!("Local transcript: {text}");
        assert!(text.to_lowercase().contains("country"));
        drop(job);
        assert!(!path.exists());
    }
    #[test]
    #[ignore = "requires the three non-streaming Sherpa models and the Windows runtime"]
    fn sherpa_models_transcribe_sample() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = repo.join("Tinglu");
        for model in crate::models::MODELS.iter().filter(|model| {
            !matches!(
                model.engine,
                crate::models::Engine::Whisper | crate::models::Engine::XAsrStreaming
            )
        }) {
            let path = model.path();
            model
                .verify(&path)
                .unwrap_or_else(|error| panic!("{}: {error}", model.name));
            let dir = tempfile::tempdir().unwrap();
            fs::copy(repo.join("verify/jfk.wav"), dir.path().join("input.wav")).unwrap();
            let mut job = Decode::start(&root, &path, "en", dir).unwrap();
            let text = loop {
                if let Some(text) = job
                    .poll()
                    .unwrap_or_else(|error| panic!("{}: {error}", model.name))
                {
                    break text;
                }
                std::thread::sleep(Duration::from_millis(50));
            };
            assert!(
                text.to_lowercase().contains("country"),
                "{}: {text}",
                model.name
            );
            println!("{}: {text}", model.name);
        }
    }
}
