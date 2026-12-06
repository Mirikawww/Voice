use std::{
    ffi::c_void,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};

use sha2::{Digest, Sha256};
use windows_sys::{Win32::Networking::WinHttp::*, core::w};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Whisper,
    XAsrStreaming,
    XAsrOffline,
    SenseVoice,
    FunAsrNano,
}

#[derive(Clone, Copy)]
struct Integrity {
    bytes: u64,
    sha256: &'static str,
}

struct Archive {
    root: &'static str,
    files: &'static [(&'static str, Integrity)],
}

pub struct Model {
    pub name: &'static str,
    pub filename: &'static str,
    integrity: Integrity,
    pub engine: Engine,
    archive: Option<Archive>,
}

pub const MODELS: [Model; 7] = [
    Model {
        name: "Whisper Tiny",
        filename: "ggml-tiny-q5_1.bin",
        integrity: Integrity {
            bytes: 32_152_673,
            sha256: "818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7",
        },
        engine: Engine::Whisper,
        archive: None,
    },
    Model {
        name: "Whisper Base",
        filename: "ggml-base-q5_1.bin",
        integrity: Integrity {
            bytes: 59_707_625,
            sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
        },
        engine: Engine::Whisper,
        archive: None,
    },
    Model {
        name: "Whisper Small",
        filename: "ggml-small-q5_1.bin",
        integrity: Integrity {
            bytes: 190_085_487,
            sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        },
        engine: Engine::Whisper,
        archive: None,
    },
    Model {
        name: "X-ASR 中英流式",
        filename: "x-asr-zh-en-streaming",
        integrity: Integrity {
            bytes: 133_895_136,
            sha256: "fa5f63d618e5a01526e275a358bb7772e403f84808a4769fba52cffd8160bf74",
        },
        engine: Engine::XAsrStreaming,
        archive: Some(Archive {
            root: "sherpa-onnx-x-asr-480ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05",
            files: &[
                (
                    "encoder.int8.onnx",
                    Integrity {
                        bytes: 155_278_641,
                        sha256: "908596dcc137a73b95be908ca55e88caa1b3dbbe8027c171615f4b0609c5eb1e",
                    },
                ),
                (
                    "decoder.onnx",
                    Integrity {
                        bytes: 11_309_084,
                        sha256: "a1cbc9eac2d5e3fb6617a218c67ad6daaa7f4e0fd225f08b2c22ab0413c8c257",
                    },
                ),
                (
                    "joiner.int8.onnx",
                    Integrity {
                        bytes: 2_581_422,
                        sha256: "aedb7fa697b2ab43f20499826fff7c997eea7d67db77be97769aeeeb726e63b3",
                    },
                ),
                (
                    "tokens.txt",
                    Integrity {
                        bytes: 58_806,
                        sha256: "b818a60878b9aae978cbb8ad594acbd403d76d1af2e31ef4197c84e2dbdba27c",
                    },
                ),
            ],
        }),
    },
    Model {
        name: "X-ASR 中英整句",
        filename: "x-asr-zh-en-offline",
        integrity: Integrity {
            bytes: 136_396_739,
            sha256: "5d02c36d7b44e886b7c8f0d8e051f8713acab96c264bb6ef9e718be39a6a2224",
        },
        engine: Engine::XAsrOffline,
        archive: Some(Archive {
            root: "sherpa-onnx-x-asr-zipformer-transducer-zh-en-punct-int8-2026-06-03",
            files: &[
                (
                    "encoder-epoch-99-avg-1.int8.onnx",
                    Integrity {
                        bytes: 161_015_713,
                        sha256: "7f6aa62056efd8af9da13e0faa81cd3f284d2fb2e3b63de56fd2dfd3450910dc",
                    },
                ),
                (
                    "decoder-epoch-99-avg-1.onnx",
                    Integrity {
                        bytes: 11_309_084,
                        sha256: "72f47405d3c1033bebccbef82f90071e7b4ba3e71b9c986f2b74244b25723aed",
                    },
                ),
                (
                    "joiner-epoch-99-avg-1.int8.onnx",
                    Integrity {
                        bytes: 2_581_422,
                        sha256: "aedb7fa697b2ab43f20499826fff7c997eea7d67db77be97769aeeeb726e63b3",
                    },
                ),
                (
                    "tokens.txt",
                    Integrity {
                        bytes: 58_806,
                        sha256: "b818a60878b9aae978cbb8ad594acbd403d76d1af2e31ef4197c84e2dbdba27c",
                    },
                ),
            ],
        }),
    },
    Model {
        name: "SenseVoice-Small",
        filename: "sense-voice-small",
        integrity: Integrity {
            bytes: 163_002_883,
            sha256: "7d1efa2138a65b0b488df37f8b89e3d91a60676e416f515b952358d83dfd347e",
        },
        engine: Engine::SenseVoice,
        archive: Some(Archive {
            root: "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
            files: &[
                (
                    "model.int8.onnx",
                    Integrity {
                        bytes: 239_233_841,
                        sha256: "c71f0ce00bec95b07744e116345e33d8cbbe08cef896382cf907bf4b51a2cd51",
                    },
                ),
                (
                    "tokens.txt",
                    Integrity {
                        bytes: 315_894,
                        sha256: "f449eb28dc567533d7fa59be34e2abca8784f771850c78a47fb731a31429a1dc",
                    },
                ),
                (
                    "LICENSE",
                    Integrity {
                        bytes: 71,
                        sha256: "221c6df10b0931a5629adad671ea48fb7747e034c414b6d2bfa275bc3dd4ea17",
                    },
                ),
            ],
        }),
    },
    Model {
        name: "Fun-ASR-Nano-2512",
        filename: "fun-asr-nano",
        integrity: Integrity {
            bytes: 841_730_611,
            sha256: "eb43d7ccc2e86b243f6a03b7df361033dda66db9523d1a92bf6aca2b50c9476b",
        },
        engine: Engine::FunAsrNano,
        archive: Some(Archive {
            root: "sherpa-onnx-funasr-nano-int8-2025-12-30",
            files: &[
                (
                    "encoder_adaptor.int8.onnx",
                    Integrity {
                        bytes: 238_277_200,
                        sha256: "d0246c823f2c34133ae0efee395d8a189c8f92643e3432f866939ee34d34492c",
                    },
                ),
                (
                    "llm.int8.onnx",
                    Integrity {
                        bytes: 600_339_316,
                        sha256: "7f0c5a508b41474b1b1ec1cdbdefafd2cf8b3642c6915a0a425265b7b7d2c960",
                    },
                ),
                (
                    "embedding.int8.onnx",
                    Integrity {
                        bytes: 155_583_106,
                        sha256: "a05d2816e284fcca29a5dccb2c14b9edeb638fd983a84cd4a447248889b6a408",
                    },
                ),
                (
                    "Qwen3-0.6B/vocab.json",
                    Integrity {
                        bytes: 2_776_833,
                        sha256: "ca10d7e9fb3ed18575dd1e277a2579c16d108e32f27439684afa0e10b1440910",
                    },
                ),
                (
                    "Qwen3-0.6B/merges.txt",
                    Integrity {
                        bytes: 1_671_853,
                        sha256: "8831e4f1a044471340f7c0a83d7bd71306a5b867e95fd870f74d0c5308a904d5",
                    },
                ),
                (
                    "Qwen3-0.6B/tokenizer.json",
                    Integrity {
                        bytes: 11_422_654,
                        sha256: "aeb13307a71acd8fe81861d94ad54ab689df773318809eed3cbe794b4492dae4",
                    },
                ),
            ],
        }),
    },
];

pub fn directory() -> PathBuf {
    crate::native::settings_file().with_file_name("models")
}

pub fn by_path(path: &Path) -> Option<&'static Model> {
    MODELS.iter().find(|model| model.path() == path)
}

impl Model {
    pub fn path(&self) -> PathBuf {
        directory().join(self.filename)
    }

    pub fn bytes(&self) -> u64 {
        self.integrity.bytes
    }

    pub fn is_installed(&self, path: &Path) -> bool {
        if let Some(archive) = &self.archive {
            archive.files.iter().all(|(name, expected)| {
                fs::metadata(path.join(name))
                    .is_ok_and(|file| file.is_file() && file.len() == expected.bytes)
            })
        } else {
            path.is_file()
        }
    }

    pub fn verify(&self, path: &Path) -> io::Result<()> {
        if let Some(archive) = &self.archive {
            for (name, expected) in archive.files {
                expected.verify_file(&path.join(name))?;
            }
            Ok(())
        } else {
            self.integrity.verify_file(path)
        }
    }

    pub fn download(&self, path: &Path, progress: impl FnMut(u64)) -> io::Result<()> {
        let directory = path.parent().expect("model path has a parent");
        fs::create_dir_all(directory)?;
        let mut temp = tempfile::Builder::new()
            .prefix("download-")
            .suffix(".part")
            .tempfile_in(directory)?;
        let (host, resource) = if let Some(archive) = &self.archive {
            (
                w!("github.com"),
                format!(
                    "/k2-fsa/sherpa-onnx/releases/download/asr-models/{}.tar.bz2",
                    archive.root
                ),
            )
        } else {
            (
                w!("huggingface.co"),
                format!(
                    "/ggerganov/whisper.cpp/resolve/main/{}?download=true",
                    self.filename
                ),
            )
        };
        self.integrity.verify_stream(
            HttpBody::open(host, &resource)?,
            temp.as_file_mut(),
            progress,
        )?;
        if let Some(archive) = &self.archive {
            let staging = tempfile::Builder::new()
                .prefix("model-")
                .tempdir_in(directory)?;
            archive.unpack(temp.reopen()?, staging.path())?;
            self.verify(staging.path())?;
            replace_directory(staging, path)
        } else {
            temp.as_file().sync_all()?;
            temp.persist(path).map_err(|error| error.error)?;
            Ok(())
        }
    }
}

fn replace_directory(staging: tempfile::TempDir, path: &Path) -> io::Result<()> {
    // Keep the previous directory recoverable if the new directory cannot be published.
    let backup = tempfile::Builder::new()
        .prefix("old-model-")
        .tempdir_in(path.parent().unwrap())?;
    let old = backup.path().join("model");
    let had_old = path.exists();
    if had_old {
        fs::rename(path, &old)?;
    }
    if let Err(error) = fs::rename(staging.path(), path) {
        if had_old {
            let backup = backup.keep();
            fs::rename(backup.join("model"), path)?;
            let _ = fs::remove_dir(backup);
        }
        return Err(error);
    }
    Ok(())
}

impl Archive {
    fn unpack(&self, file: File, directory: &Path) -> io::Result<()> {
        let mut archive = tar::Archive::new(bzip2::read::BzDecoder::new(io::BufReader::new(file)));
        for entry in archive.entries()? {
            let mut entry = entry?;
            let path = entry.path()?;
            let Ok(relative) = path.strip_prefix(self.root) else {
                continue;
            };
            let Some(&(name, expected)) = self
                .files
                .iter()
                .find(|(name, _)| relative == Path::new(name))
            else {
                continue;
            };
            if !entry.header().entry_type().is_file() || entry.size() != expected.bytes {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "模型归档文件无效",
                ));
            }
            // Only trusted catalog paths are used for output; never follow archive links.
            let target = directory.join(name);
            fs::create_dir_all(target.parent().unwrap())?;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)?;
            io::copy(&mut entry, &mut file)?;
            file.sync_all()?;
        }
        Ok(())
    }
}

impl Integrity {
    fn verify_file(&self, path: &Path) -> io::Result<()> {
        let file = File::open(path)?;
        if file.metadata()?.len() != self.bytes {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "模型大小不符"));
        }
        self.verify_stream(file, io::sink(), |_| {})
    }

    fn verify_stream(
        &self,
        mut source: impl Read,
        mut dest: impl Write,
        mut progress: impl FnMut(u64),
    ) -> io::Result<()> {
        let mut sha = Sha256::new();
        let mut received = 0;
        let mut buffer = vec![0; 128 * 1024];
        loop {
            let count = source.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            received += count as u64;
            if received > self.bytes {
                break;
            }
            dest.write_all(&buffer[..count])?;
            sha.update(&buffer[..count]);
            progress(received);
        }
        if received != self.bytes {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "模型大小不符"));
        }
        if format!("{:x}", sha.finalize()) != self.sha256 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "模型 SHA-256 校验失败",
            ));
        }
        Ok(())
    }
}

struct HttpHandle(*mut c_void);

impl HttpHandle {
    fn new(handle: *mut c_void) -> io::Result<Self> {
        if handle.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(handle))
        }
    }
}

impl Drop for HttpHandle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

struct HttpBody {
    request: HttpHandle,
    _connection: HttpHandle,
    _session: HttpHandle,
}

impl HttpBody {
    fn open(host: *const u16, resource: &str) -> io::Result<Self> {
        let resource = crate::native::wide(resource);
        unsafe {
            let session = HttpHandle::new(WinHttpOpen(
                w!("Voice"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            ))?;
            let redirect = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
            check(WinHttpSetOption(
                session.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&raw const redirect).cast(),
                4,
            ))?;
            check(WinHttpSetTimeouts(
                session.0, 10_000, 15_000, 15_000, 30_000,
            ))?;
            let connection = HttpHandle::new(WinHttpConnect(session.0, host, 443, 0))?;
            let request = HttpHandle::new(WinHttpOpenRequest(
                connection.0,
                w!("GET"),
                resource.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
            check(WinHttpReceiveResponse(request.0, null_mut()))?;
            let mut status = 0_u32;
            let mut size = size_of::<u32>() as u32;
            check(WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&raw mut status).cast(),
                &mut size,
                null_mut(),
            ))?;
            if status != 200 {
                return Err(io::Error::other(format!("下载服务器返回 HTTP {status}")));
            }
            Ok(Self {
                request,
                _connection: connection,
                _session: session,
            })
        }
    }
}

impl Read for HttpBody {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut count = 0;
        let length = buffer.len().min(u32::MAX as usize) as u32;
        check(unsafe {
            WinHttpReadData(
                self.request.0,
                buffer.as_mut_ptr().cast(),
                length,
                &mut count,
            )
        })?;
        Ok(count as usize)
    }
}

fn check(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_truncated_oversized_and_corrupted_model_data() {
        let model = Integrity {
            bytes: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        for invalid in [b"ab".as_slice(), b"abcd", b"abd"] {
            assert!(model.verify_stream(invalid, io::sink(), |_| {}).is_err());
        }
        let mut output = Vec::new();
        model
            .verify_stream(b"abc".as_slice(), &mut output, |_| {})
            .unwrap();
        assert_eq!(output, b"abc");
    }
}
