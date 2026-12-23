//! Finding and reading the files of real sessions, for the programs beside this directory.

use std::error::Error;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Reads a list of paths and writes the unpacked size and bytes of each.
const UNPACK: &str = "
import sys, compression.zstd as zstd
for path in sys.stdin.buffer:
    data = zstd.decompress(open(path[:-1], 'rb').read())
    sys.stdout.buffer.write(len(data).to_bytes(8, 'little') + data)
    sys.stdout.buffer.flush()
";

/// The program that unpacks files.
pub struct Unpacker(Child);

impl Unpacker {
    pub fn new() -> Result<Unpacker, Box<dyn Error>> {
        let mut python = Command::new("python3");
        python.args(["-I", "-c", UNPACK]);
        python.stdin(Stdio::piped()).stdout(Stdio::piped());
        Ok(Unpacker(python.spawn()?))
    }

    pub fn read(&mut self, path: &Path) -> Result<Vec<u8>, Box<dyn Error>> {
        if !is_packed(path) {
            return Ok(fs::read(path)?);
        }
        let input = self.0.stdin.as_mut().ok_or("no input")?;
        input.write_all(path.as_os_str().as_encoded_bytes())?;
        input.write_all(b"\n")?;
        input.flush()?;
        let output = self.0.stdout.as_mut().ok_or("no output")?;
        let mut size = [0; 8];
        output.read_exact(&mut size)?;
        let mut bytes = vec![0; usize::try_from(u64::from_le_bytes(size))?];
        output.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

pub fn is_packed(path: &Path) -> bool {
    path.extension().is_some_and(|end| end == "zst")
}

/// The session files below a directory, with their sizes.
pub fn find(directory: &Path, found: &mut Vec<(u64, PathBuf)>) -> Result<(), Box<dyn Error>> {
    for item in fs::read_dir(directory)? {
        let item = item?;
        let (kind, path) = (item.file_type()?, item.path());
        let name = item.file_name();
        let name = name.to_string_lossy();
        if kind.is_dir() {
            find(&path, found)?;
        } else if kind.is_file() && (name.ends_with(".jsonl") || name.ends_with(".jsonl.zst")) {
            found.push((item.metadata()?.len(), path));
        }
    }
    Ok(())
}
