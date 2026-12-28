//! Made-up events for the tests here.

use std::io::Write;

use dragonfly_core::Timestamp;

use crate::cameo;
use crate::gdelt::{ExportFile, Stream};

/// One row of an export file. The columns that no test asks for say something harmless.
#[derive(Clone)]
pub struct Row {
    pub id: u64,
    /// `YYYYMMDDHHMMSS`
    pub stamp: String,
    /// `YYYYMMDD`
    pub happened: String,
    pub one: String,
    pub two: String,
    pub code: String,
    pub url: String,
    pub mentions: u32,
}

impl Row {
    pub fn new(id: u64, stamp: &str, one: &str, two: &str, code: &str, url: &str) -> Row {
        Row {
            id,
            stamp: stamp.into(),
            happened: stamp[..8].into(),
            one: one.into(),
            two: two.into(),
            code: code.into(),
            url: url.into(),
            mentions: 1,
        }
    }

    pub fn columns(&self) -> Vec<String> {
        let mut c = vec![String::new(); 61];
        let mut set = |i: usize, v: &str| c[i] = v.to_string();
        set(0, &self.id.to_string());
        set(1, &self.happened);
        set(2, &self.happened[..6]);
        set(3, &self.happened[..4]);
        set(4, &format!("{}.5", &self.happened[..4]));
        for (i, a) in [(5, &self.one), (15, &self.two)] {
            set(i, &format!("{a}GOV"));
            set(i + 1, &format!("SOMEBODY OF {a}"));
            set(i + 2, a);
            set(i + 7, "GOV");
        }
        set(25, "1");
        set(26, &self.code);
        set(27, self.code.get(..3).unwrap_or(&self.code));
        set(28, &self.code[..2]);
        set(29, &cameo::quad_class(&self.code[..2]).unwrap_or(0).to_string());
        set(30, "-2.0");
        set(31, &self.mentions.to_string());
        set(32, "1");
        set(33, &self.mentions.to_string());
        set(34, "-1.25");
        for i in [35, 43, 51] {
            set(i, "1");
            set(i + 1, "Nowhere");
            set(i + 5, "-25.066667");
            set(i + 6, "-130.1");
        }
        set(59, &self.stamp);
        set(60, &self.url);
        c
    }

    pub fn line(&self) -> String {
        self.columns().join("\t")
    }
}

pub fn text(rows: &[Row]) -> String {
    rows.iter().map(|r| r.line() + "\n").collect()
}

/// An archive with one file.
pub fn zipped(name: &str, content: &[u8]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(content).unwrap();
    z.finish().unwrap().into_inner()
}

/// The export file with these rows, as the list would name it.
pub fn export(stream: Stream, stamp: &str, content: &str) -> (ExportFile, Vec<u8>) {
    let time: Timestamp = stamp.parse().unwrap();
    let mut f = ExportFile { stream, stamp: time, bytes: 0, md5: [0; 16] };
    let archive = zipped(f.name().strip_suffix(".zip").unwrap(), content.as_bytes());
    f.bytes = archive.len() as u64;
    f.md5 = md5::Digest::finalize(<md5::Md5 as md5::Digest>::new_with_prefix(&archive)).into();
    (f, archive)
}

/// Export files with their list, as GDELT has them on its server.
pub struct Server {
    folder: tempfile::TempDir,
    files: std::collections::BTreeMap<Timestamp, (ExportFile, std::path::PathBuf)>,
    stream: Stream,
}

impl Server {
    pub fn new(stream: Stream) -> Server {
        Server { folder: tempfile::tempdir().unwrap(), files: Default::default(), stream }
    }

    /// The file of a quarter of an hour, instead of the one that was there.
    pub fn put(&mut self, stamp: &str, rows: &[Row]) -> &mut Server {
        self.put_text(stamp, &text(rows))
    }

    pub fn put_text(&mut self, stamp: &str, content: &str) -> &mut Server {
        let (f, archive) = export(self.stream, stamp, content);
        let path = self.folder.path().join(crate::made_up::sum(&archive));
        std::fs::write(&path, archive).unwrap();
        self.files.insert(f.stamp, (f, path));
        self
    }

    /// Files without rows for the first quarters of an hour of a day that has none yet.
    pub fn fill(&mut self, day: &str, quarters: usize) -> &mut Server {
        let first = format!("{day}T00:00:00Z").parse::<Timestamp>().unwrap().as_second();
        for q in 0..quarters {
            let t = Timestamp::from_second(first + 900 * q as i64).unwrap();
            if !self.files.contains_key(&t) {
                self.put(&t.to_string(), &[]);
            }
        }
        self
    }

    /// The file stays in the list and is gone or damaged.
    pub fn spoil(&mut self, stamp: &str, content: Option<&[u8]>) {
        let path = &mut self.files.get_mut(&stamp.parse().unwrap()).unwrap().1;
        *path = self.folder.path().join("spoilt");
        match content {
            Some(c) => std::fs::write(path, c).unwrap(),
            None => drop(std::fs::remove_file(path)),
        }
    }

    pub fn open(&self) -> dragonfly_core::Folder {
        let mut list = String::new();
        let at: Timestamp = "2030-01-01T00:00:00Z".parse().unwrap();
        let mut folder = dragonfly_core::Folder::new();
        for (f, path) in self.files.values() {
            let url = f.url().replace("https://", "http://");
            let md5: String = f.md5.iter().map(|b| format!("{b:02x}")).collect();
            list += &format!("{} {md5} {url}\n", f.bytes);
            for other in ["mentions.CSV.zip", "gkg.csv.zip"] {
                list += &format!("77 {md5} {}\n", url.replace("export.CSV.zip", other));
            }
            folder = folder.with(&f.url(), path, at);
        }
        let name = ["masterfilelist.txt", "masterfilelist-translation.txt"][self.stream as usize];
        let path = self.folder.path().join(name);
        std::fs::write(&path, list).unwrap();
        folder.with(&format!("https://data.gdeltproject.org/gdeltv2/{name}"), path, at)
    }
}

fn sum(bytes: &[u8]) -> String {
    dragonfly_core::ContentHash::of(bytes).to_string()
}
