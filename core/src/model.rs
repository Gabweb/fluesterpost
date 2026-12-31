//! Finds the model files that the user downloaded, checks them and prepares them for this CPU.
use crate::helper;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs::{DirBuilder, File, Metadata, Permissions};
use std::io::Read;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The original model, as its maker publishes it. This program never opens the page: the user does.
pub struct Original {
    pub page: &'static str,
    pub files: &'static [Part],
}

pub struct Part {
    pub name: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

/// Revision e7a14c47621a0b2f905fe22e42f601ac0e218201.
pub const LARGE: Original = Original {
    page: "https://huggingface.co/CohereLabs/cohere-transcribe-2.0",
    files: &[
        Part {
            name: "model.safetensors",
            size: 4_294_823_566,
            sha256: "fa297096a0ca09110b7d21c89a8987ed5e8bfbd377809221dd45f0da11319e30",
        },
        Part {
            name: "config.json",
            size: 1_938,
            sha256: "ef82fbeab78cb16d616784ca68a0b718c1fefde75bb22de1703fb7a9fa006a68",
        },
        Part {
            name: "tokenizer.json",
            size: 1_816_684,
            sha256: "e1d0e811976d86979b8d4320d26b52c626b45588b1d9bb39846613bdb054fee5",
        },
    ],
};
/// Packed by this version of the layout. Count up when Quill changes it.
const PACKED: &str = "large-q8-v1.packed";

type Stamp = (u64, Option<SystemTime>);

fn stamp(about: &Metadata) -> Stamp {
    (about.len(), about.modified().ok())
}

pub struct Store {
    folder: PathBuf,
    original: &'static Original,
    /// Files that do not work. They are not read again until one changes.
    refused: Option<Vec<Stamp>>,
    said: Option<Value>,
    /// This run made the packed file. If it does not work, a second try does not help.
    fresh: bool,
}

impl Store {
    pub fn new(folder: PathBuf, original: &'static Original) -> std::io::Result<Store> {
        // Only this user can bring or change a model.
        DirBuilder::new().recursive(true).mode(0o700).create(&folder)?;
        std::fs::set_permissions(&folder, Permissions::from_mode(0o700))?;
        Ok(Store { folder, original, refused: None, said: None, fresh: false })
    }

    pub fn packed(&self) -> PathBuf {
        self.folder.join(PACKED)
    }

    /// What is there of each file.
    fn found(&self) -> Vec<Option<Stamp>> {
        let about = |part: &Part| std::fs::metadata(self.folder.join(part.name)).ok().map(|about| stamp(&about));
        self.original.files.iter().map(about).collect()
    }

    /// Reports a state once, not each time somebody looks.
    pub fn say(&mut self, state: &str, message: &str, say: &mut dyn FnMut(Value)) {
        let found = self.found();
        let files: Vec<Value> = self
            .original
            .files
            .iter()
            .zip(&found)
            .map(|(part, found)| {
                json!({"name": part.name, "size": part.size, "sha256": part.sha256, "there": found.is_some()})
            })
            .collect();
        let news = json!({
            "event": "model", "state": state, "message": message, "folder": self.folder, "page": self.original.page,
            "files": files,
        });
        if self.said.as_ref() != Some(&news) {
            self.said = Some(news.clone());
            say(news);
        }
    }

    /// Gives the packed model, if it is there or can be made. Call it again later if not: the user can bring the files at any
    /// time.
    pub fn look(&mut self, say: &mut dyn FnMut(Value)) -> Option<PathBuf> {
        if self.packed().exists() {
            return Some(self.packed());
        }
        let Some(stamps) = self.found().into_iter().collect::<Option<Vec<Stamp>>>() else {
            self.refused = None;
            self.say("missing", "", say);
            return None;
        };
        if self.refused.as_ref() == Some(&stamps) {
            return None;
        }
        let parts = self.original.files;
        // A download or a copy that still runs is smaller.
        if let Some((part, _)) = parts.iter().zip(&stamps).find(|(part, stamp)| stamp.0 < part.size) {
            self.say("incomplete", part.name, say);
            return None;
        }
        self.say("checking", "", say);
        for part in parts {
            let problem = match checksum(&self.folder.join(part.name)) {
                Ok(sum) if sum == part.sha256 => continue,
                Ok(_) => ("other", part.name.to_string()),
                Err(error) => ("failed", format!("{}: {error}", part.name)),
            };
            self.refused = Some(stamps);
            self.say(problem.0, &problem.1, say);
            return None;
        }
        self.say("packing", "", say);
        match helper::pack(&self.folder, &self.packed()) {
            Ok(()) => {
                self.fresh = true;
                Some(self.packed())
            }
            Err(error) => {
                self.refused = Some(stamps);
                self.say("failed", &error.to_string(), say);
                None
            }
        }
    }

    /// The engine can not read the packed file, e.g. because it comes from another computer. It is made again, but only once.
    pub fn reject(&mut self, say: &mut dyn FnMut(Value)) {
        if let Err(error) = std::fs::remove_file(self.packed()) {
            eprintln!("{}: {error}", self.packed().display());
        }
        if self.fresh {
            self.refused = self.found().into_iter().collect();
            self.say("failed", "the speech engine can not open it", say);
        }
    }

    /// The packed model is enough. Only the files that the user downloaded go away.
    pub fn delete_download(&self) -> std::io::Result<()> {
        if !self.packed().exists() {
            return Err(std::io::Error::other("the packed model is missing"));
        }
        for part in self.original.files {
            match std::fs::remove_file(self.folder.join(part.name)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }
}

fn checksum(path: &Path) -> std::io::Result<String> {
    let (mut file, mut hash) = (File::open(path)?, Sha256::new());
    let mut block = vec![0; 1 << 20];
    loop {
        match file.read(&mut block)? {
            0 => return Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect()),
            n => hash.update(&block[..n]),
        }
    }
}

/// Reads the file once in the background. Without this, the first dictation after a break is slow.
pub fn warm_up(path: PathBuf) {
    std::thread::spawn(move || {
        let Ok(mut file) = File::open(path) else { return };
        let mut block = vec![0; 4 << 20];
        while matches!(file.read(&mut block), Ok(1..)) {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    // The SHA-256 of "right" and of "{}".
    static SMALL: Original = Original {
        page: "",
        files: &[
            Part {
                name: "weights",
                size: 5,
                sha256: "27042f4e6eca7d0b2a7ee4026df2ecfa51d3339e6d122aa099118ecd8563bad9",
            },
            Part { name: "sizes", size: 2, sha256: "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a" },
        ],
    };

    #[test]
    fn says_each_state_once() {
        let folder = std::env::temp_dir().join(format!("fluesterpost-model-{}", std::process::id()));
        let mut store = Store::new(folder.clone(), &SMALL).unwrap();
        assert_eq!(std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777, 0o700);
        let mut look = || {
            let mut states = Vec::new();
            let mut say = |news: Value| {
                let there = news["files"].as_array().unwrap().iter().filter(|file| file["there"] == true).count();
                states.push(format!(
                    "{} {there} {}",
                    news["state"].as_str().unwrap(),
                    news["message"].as_str().unwrap()
                ));
            };
            assert!(store.look(&mut say).is_none());
            states
        };
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        assert_eq!(look(), ["missing 0 "]);
        assert!(look().is_empty());
        write("sizes", "{}");
        assert_eq!(look(), ["missing 1 "]);
        write("weights", "rig");
        assert_eq!(look(), ["incomplete 2 weights"]);
        write("weights", "wrong!");
        assert_eq!(look(), ["checking 2 ", "other 2 weights"]);
        assert!(look().is_empty());
        // The checksums are right, but the test program can not pack them.
        write("weights", "right");
        let states = look();
        assert_eq!(states[..2], ["checking 2 ", "packing 2 "]);
        assert!(states[2].starts_with("failed 2 "));
        assert!(store.delete_download().is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
