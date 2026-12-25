//! What is downloaded for the computer to hear and speak by itself, and
//! where it is kept.

use sha2::{Digest as _, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const RELEASES: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download";

/// As it was on a given day: what is there may be replaced.
const QWEN: &str = "https://huggingface.co/Serveurperso/Qwen3-TTS-GGUF/resolve/b7ee2e8c7459c3bea99da23e3d178125a7d1713c";

/// Where the program that runs the voices of a graphics card is downloaded
/// from, as an archive of the folder `natural`, with its SHA-256 and its
/// size. Nobody publishes one yet: it is only looked for beside the
/// application, and this is the one place to fill once somebody does.
const PROGRAM: Option<(&str, &str, u64)> = None;
/// The file it is.
pub const SERVER: &str = if cfg!(windows) { "tts-server.exe" } else { "tts-server" };

/// What former versions downloaded, and this one doesn't use.
const FORMER: [&str; 1] = ["sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-320ms-int8-2026-06-11"];

/// Something to download.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// Hears English and French, among others, whatever the accent.
    Recogniser,
    /// Speaks them, with one accent for all.
    Voice,
    /// Speaks French as the French do.
    French,
    /// Tells speech from other sounds.
    Activity,
    /// Tells one voice from another, for the user's to be known.
    Speaker,
    /// Tells when each of several people speaks, for the notes.
    Turns,
    /// Speaks both languages as their own, on a graphics card.
    Natural,
    /// Turns what [`Model::Natural`] makes into sound.
    NaturalCodec,
    /// The program that runs them.
    NaturalProgram,
}

impl Model {
    pub const ALL: [Model; 9] = [
        Model::Recogniser,
        Model::Voice,
        Model::French,
        Model::Activity,
        Model::Speaker,
        Model::Turns,
        Model::Natural,
        Model::NaturalCodec,
        Model::NaturalProgram,
    ];
    /// All that a graphics card needs to speak.
    pub const NATURAL: [Model; 3] = [Model::NaturalProgram, Model::NaturalCodec, Model::Natural];

    /// All that tells who says what in a room.
    pub const APART: [Model; 2] = [Model::Speaker, Model::Turns];

    /// What the computer needs to hear and to speak by itself, in French
    /// with one of the voices of France.
    pub fn needed(french: bool) -> Vec<Model> {
        let voice = if french { Model::French } else { Model::Voice };
        vec![Model::Activity, voice, Model::Recogniser]
    }

    /// The folder or file it is, among the models.
    pub fn name(self) -> &'static str {
        match self {
            Model::Recogniser => "sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8",
            Model::Voice => "sherpa-onnx-supertonic-3-tts-int8-2026-05-11",
            Model::French => "pocket-french-int8",
            Model::Activity => "silero_vad.onnx",
            Model::Speaker => "3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx",
            Model::Turns => "sherpa-onnx-pyannote-segmentation-3-0",
            Model::Natural => "qwen-talker-1.7b-base-Q8_0.gguf",
            Model::NaturalCodec => "qwen-tokenizer-12hz-Q8_0.gguf",
            Model::NaturalProgram => "natural",
        }
    }

    /// Where it is downloaded from.
    pub fn url(self) -> String {
        match self {
            Model::Recogniser => format!("{RELEASES}/asr-models/{}.tar.bz2", self.name()),
            Model::Voice => format!("{RELEASES}/tts-models/{}.tar.bz2", self.name()),
            // sherpa-onnx has only the English one among its own.
            Model::French => format!(
                "https://huggingface.co/Duf-1/pocket-tts-sherpa-onnx/resolve/main/{}.tar.bz2",
                self.name()
            ),
            Model::Activity => format!("{RELEASES}/asr-models/{}", self.name()),
            // The name is misspelt there.
            Model::Speaker => format!("{RELEASES}/speaker-recongition-models/{}", self.name()),
            Model::Turns => format!("{RELEASES}/speaker-segmentation-models/{}.tar.bz2", self.name()),
            Model::Natural | Model::NaturalCodec => format!("{QWEN}/{}", self.name()),
            Model::NaturalProgram => PROGRAM.map(|(address, ..)| address).unwrap_or_default().into(),
        }
    }

    /// Whether it can be downloaded.
    pub fn comes(self) -> bool {
        self != Model::NaturalProgram || PROGRAM.is_some()
    }

    /// Whether it comes in an archive.
    pub fn archived(self) -> bool {
        !matches!(self, Model::Activity | Model::Speaker | Model::Natural | Model::NaturalCodec)
    }

    /// The SHA-256 of what is downloaded: what its publisher gives, or what
    /// was tried.
    fn sha256(self) -> &'static str {
        match self {
            Model::Recogniser => "d216b71d7f628b3f2f2a20ee7ead39ff0b075984959eb4bf6ddf8dc8da737c09",
            Model::Voice => "82fa96f91c4ef8abaae3a14a3f4153facf88bed821d1f7331cec2700f432c427",
            Model::French => "e8ade9d1043dfec6e5d0e85770171cf5363d2def53196e9c19dbb1624095f9ef",
            Model::Activity => "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
            Model::Speaker => "53cab20ba8f2eb2f6e2d89ecc18e88ef3222169b61b4419cbc13666744a4574b",
            Model::Turns => "24615ee884c897d9d2ba09bb4d30da6bb1b15e685065962db5b02e76e4996488",
            Model::Natural => "4b9a33a236908dd9435a42f7a396e38038329d053b704342a6413c08544c4fda",
            Model::NaturalCodec => "1883beeed99348fc35e23dd225e9082f93f6f8c109330a33d935baa8acdbfd94",
            Model::NaturalProgram => PROGRAM.map(|(_, sha256, _)| sha256).unwrap_or_default(),
        }
    }

    /// The bytes it downloads.
    pub fn size(self) -> u64 {
        match self {
            Model::Recogniser => 487_134_290,
            Model::Voice => 128_774_318,
            Model::French => 85_977_560,
            Model::Activity => 643_854,
            Model::Speaker => 28_281_165,
            Model::Turns => 6_958_444,
            Model::Natural => 2_079_448_256,
            Model::NaturalCodec => 291_150_624,
            Model::NaturalProgram => PROGRAM.map(|(.., size)| size).unwrap_or_default(),
        }
    }

    /// The files it needs, in its folder.
    pub fn files(self) -> &'static [&'static str] {
        match self {
            Model::Recogniser => &[
                "encoder.int8.onnx",
                "decoder.int8.onnx",
                "joiner.int8.onnx",
                "tokens.txt",
            ],
            Model::Voice => &[
                "duration_predictor.int8.onnx",
                "text_encoder.int8.onnx",
                "vector_estimator.int8.onnx",
                "vocoder.int8.onnx",
                "tts.json",
                "unicode_indexer.bin",
                "voice.bin",
            ],
            Model::French => &[
                "lm_main.int8.onnx",
                "lm_flow.int8.onnx",
                "encoder.onnx",
                "decoder.onnx",
                "text_conditioner.onnx",
                "vocab.json",
                "token_scores.json",
                "voices/estelle.wav",
                "voices/fabien.wav",
            ],
            Model::Turns => &["model.onnx"],
            Model::Activity | Model::Speaker | Model::Natural | Model::NaturalCodec => &[],
            Model::NaturalProgram => &[SERVER],
        }
    }
}

/// The folder the models are kept in.
#[derive(Clone, Debug)]
pub struct Models(PathBuf);

impl Models {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self(folder.into())
    }

    pub fn folder(&self) -> &Path {
        &self.0
    }

    pub fn path(&self, model: Model) -> PathBuf {
        self.0.join(model.name())
    }

    /// The program that runs the voices of a graphics card: beside the
    /// application, or downloaded.
    pub fn program(&self) -> Option<PathBuf> {
        let beside = std::env::current_exe().ok();
        beside
            .as_deref()
            .and_then(Path::parent)
            .map(|folder| folder.join(Model::NaturalProgram.name()))
            .into_iter()
            .chain([self.path(Model::NaturalProgram)])
            .map(|folder| folder.join(SERVER))
            .find(|program| program.is_file())
    }

    /// Whether `model` is there, whole.
    pub fn has(&self, model: Model) -> bool {
        if model == Model::NaturalProgram {
            return self.program().is_some();
        }
        let path = self.path(model);
        if model.files().is_empty() {
            return path.is_file();
        }
        model.files().iter().all(|file| path.join(file).is_file())
    }

    /// Those of `needed` that are not there yet.
    pub fn missing(&self, needed: &[Model]) -> Vec<Model> {
        needed
            .iter()
            .copied()
            .filter(|model| !self.has(*model))
            .collect()
    }

    /// Downloads `model` with `fetch`, which writes what is at an address
    /// into a file. Waits. A download that isn't the one expected is not
    /// kept, and a model is there whole or not at all. What came of one that
    /// was cut stays, for `fetch` to go on with it another time.
    pub fn download(
        &self,
        model: Model,
        fetch: impl FnOnce(&str, &Path) -> Result<(), String>,
    ) -> Result<(), String> {
        let unwritable = |error: io::Error| {
            log::warn!("models: {} couldn't be saved: {error}", model.name());
            "The model couldn't be saved on this computer.".to_string()
        };
        fs::create_dir_all(&self.0).map_err(unwritable)?;
        let partial = Partial(self.0.join(format!(".{}.download", model.name())));
        if let Err(why) = fetch(&model.url(), &partial.0) {
            std::mem::forget(partial);
            return Err(why);
        }
        let mut hasher = Sha256::new();
        io::copy(
            &mut fs::File::open(&partial.0).map_err(unwritable)?,
            &mut Hashing(&mut hasher),
        )
        .map_err(unwritable)?;
        let found: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if found != model.sha256() {
            log::warn!("models: {} has the SHA-256 {found}", model.name());
            return Err("The download isn't the one expected, so it wasn't kept.".into());
        }
        if !model.archived() {
            return fs::rename(&partial.0, self.path(model)).map_err(unwritable);
        }
        let staging = Partial(self.0.join(format!(".{}.partial", model.name())));
        staging.remove();
        let archive = io::BufReader::new(fs::File::open(&partial.0).map_err(unwritable)?);
        // Refuses what would land outside the folder.
        tar::Archive::new(bzip2::read::BzDecoder::new(archive))
            .unpack(&staging.0)
            .map_err(unwritable)?;
        let path = self.path(model);
        if path.exists() {
            fs::remove_dir_all(&path).map_err(unwritable)?;
        }
        fs::rename(staging.0.join(model.name()), &path).map_err(unwritable)
    }

    /// Removes the models of former versions, which nothing uses any more.
    pub fn forget_former(&self) {
        for former in FORMER {
            let path = self.0.join(former);
            if path.is_dir()
                && let Err(error) = fs::remove_dir_all(&path)
            {
                log::warn!("models: {former} couldn't be removed: {error}");
            }
        }
    }

    /// The file `file` of `model`, as the engines take a path.
    pub(crate) fn file(&self, model: Model, file: &str) -> Option<String> {
        Some(self.path(model).join(file).display().to_string())
    }
}

/// A file or folder of a download under way, removed once it is done with.
struct Partial(PathBuf);

impl Partial {
    fn remove(&self) {
        let _ = if self.0.is_dir() {
            fs::remove_dir_all(&self.0)
        } else {
            fs::remove_file(&self.0)
        };
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        self.remove();
    }
}

struct Hashing<'a>(&'a mut Sha256);

impl io::Write for Hashing<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_is_there_when_all_its_files_are() {
        let folder = tempfile::tempdir().expect("a folder");
        let models = Models::new(folder.path());
        let needed = Model::needed(false);
        assert_eq!(models.missing(&needed), needed);
        std::fs::write(models.path(Model::Activity), b"x").expect("written");
        std::fs::create_dir(models.path(Model::Voice)).expect("made");
        for file in &Model::Voice.files()[1..] {
            std::fs::write(models.path(Model::Voice).join(file), b"x").expect("written");
        }
        assert_eq!(models.missing(&needed), [Model::Voice, Model::Recogniser]);
        assert_eq!(models.missing(&Model::needed(true)), [Model::French, Model::Recogniser]);
    }

    #[test]
    fn a_download_that_was_cut_goes_on() {
        let folder = tempfile::tempdir().expect("a folder");
        let models = Models::new(folder.path());
        let cut = models.download(Model::Natural, |_, file| {
            std::fs::write(file, b"half").map_err(|error| error.to_string())?;
            Err("cut".into())
        });
        assert_eq!(cut, Err("cut".into()));
        assert!(!models.has(Model::Natural));
        let _ = models.download(Model::Natural, |_, file| {
            assert_eq!(std::fs::read(file).expect("kept"), b"half");
            Ok(())
        });
        // It wasn't the one expected in the end.
        assert_eq!(std::fs::read_dir(models.folder()).expect("made").count(), 0);
    }

    #[test]
    fn a_download_that_isn_t_the_one_expected_is_not_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let models = Models::new(folder.path().join("models"));
        for model in Model::ALL {
            let tried = models.download(model, |_, file| {
                std::fs::write(file, b"something else").map_err(|error| error.to_string())
            });
            assert!(tried.is_err());
            assert!(!models.has(model));
        }
        assert_eq!(std::fs::read_dir(models.folder()).expect("made").count(), 0);
    }
}
