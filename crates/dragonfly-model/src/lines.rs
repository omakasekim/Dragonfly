//! Large text files, line by line, with bounds: a file from the network may be broken or hostile.

use std::io::{BufRead, BufReader, Error, ErrorKind, Read, Result};

/// Hands out one line after the other without taking new memory for each.
pub struct Lines<R> {
    from: R,
    line: Vec<u8>,
    longest: usize,
    /// Of the line that was read last, from 1 on.
    pub number: u64,
}

impl<R: BufRead> Lines<R> {
    /// A line of more than `longest` bytes is an error.
    pub fn new(from: R, longest: usize) -> Lines<R> {
        Lines { from, line: Vec::new(), longest, number: 0 }
    }

    /// The next line without its end, or `None` after the last one.
    pub fn next(&mut self) -> Result<Option<&[u8]>> {
        self.line.clear();
        loop {
            let some = match self.from.fill_buf() {
                Ok(b) => b,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            if some.is_empty() {
                if self.line.is_empty() {
                    return Ok(None);
                }
                break;
            }
            let end = some.iter().position(|b| *b == b'\n');
            let part = &some[..end.unwrap_or(some.len())];
            if self.line.len() + part.len() > self.longest {
                let text = format!("line {} has more than {} bytes", self.number + 1, self.longest);
                return Err(Error::new(ErrorKind::InvalidData, text));
            }
            self.line.extend_from_slice(part);
            let used = part.len() + usize::from(end.is_some());
            self.from.consume(used);
            if end.is_some() {
                break;
            }
        }
        if self.line.last() == Some(&b'\r') {
            self.line.pop();
        }
        self.number += 1;
        Ok(Some(&self.line))
    }
}

/// Reads on until `most` bytes, and then says that there are too many, where `Read::take` would pretend that the file ends.
pub struct AtMost<R> {
    from: R,
    left: u64,
}

impl<R: Read> AtMost<R> {
    pub fn new(from: R, most: u64) -> AtMost<R> {
        AtMost { from, left: most }
    }
}

impl<R: Read> Read for AtMost<R> {
    fn read(&mut self, to: &mut [u8]) -> Result<usize> {
        let n = self.from.read(to)?;
        self.left = self
            .left
            .checked_sub(n as u64)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "the file is much larger than such a file can be"))?;
        Ok(n)
    }
}

/// The content of a file, unpacked if it is packed with gzip, and at most `most` bytes of it.
pub fn unpacked(file: impl Read + 'static, most: u64) -> Result<Box<dyn BufRead>> {
    let mut file = BufReader::with_capacity(1 << 16, file);
    let packed = file.fill_buf()?.starts_with(&[0x1f, 0x8b]);
    let plain: Box<dyn Read> =
        if packed { Box::new(flate2::bufread::MultiGzDecoder::new(file)) } else { Box::new(file) };
    Ok(Box::new(BufReader::with_capacity(1 << 18, AtMost::new(plain, most))))
}

/// A finite number, written as machines write it.
pub fn number(text: &[u8]) -> Option<f64> {
    let text = std::str::from_utf8(text).ok()?;
    let plain = text.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+' | b'e' | b'E'));
    if plain { text.parse().ok().filter(|v: &f64| v.is_finite()) } else { None }
}

/// A year of which there can be data. The bounds also see to it that nobody has to think of the difference between two years
/// that a broken file made up.
pub fn year(text: &str) -> Option<i16> {
    text.trim().parse().ok().filter(|y| (1990..2100).contains(y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn all(text: &[u8], buffer: usize, longest: usize) -> Result<Vec<String>> {
        let mut lines = Lines::new(BufReader::with_capacity(buffer, text), longest);
        let mut out = Vec::new();
        while let Some(line) = lines.next()? {
            out.push(String::from_utf8_lossy(line).into_owned());
        }
        Ok(out)
    }

    #[test]
    fn lines_of_every_kind() {
        for buffer in [1, 2, 3, 100] {
            assert_eq!(all(b"ab\r\n\ncde\nf", buffer, 3).unwrap(), ["ab", "", "cde", "f"], "{buffer}");
            assert_eq!(all(b"", buffer, 3).unwrap(), Vec::<String>::new());
            assert_eq!(all(b"\n", buffer, 3).unwrap(), [""]);
            assert!(all(b"ab\nabcd\n", buffer, 3).unwrap_err().to_string().contains("line 2 has more than 3 bytes"));
        }
    }

    #[test]
    fn packed_or_not_and_never_without_an_end() {
        let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        packed.write_all(b"one\ntwo\n").unwrap();
        let packed = packed.finish().unwrap();
        // Two of them, one after the other, are one file for gzip.
        for bytes in [b"one\ntwo\n".to_vec(), packed.clone()] {
            let mut text = String::new();
            unpacked(Cursor::new(bytes), 8).unwrap().read_to_string(&mut text).unwrap();
            assert_eq!(text, "one\ntwo\n");
        }
        let twice = [packed.clone(), packed.clone()].concat();
        let mut text = String::new();
        unpacked(Cursor::new(twice), 100).unwrap().read_to_string(&mut text).unwrap();
        assert_eq!(text, "one\ntwo\none\ntwo\n");
        let e = unpacked(Cursor::new(packed.clone()), 7).unwrap().read_to_end(&mut Vec::new()).unwrap_err();
        assert!(e.to_string().contains("much larger"), "{e}");
        let cut = packed[..packed.len() - 3].to_vec();
        assert!(unpacked(Cursor::new(cut), 100).unwrap().read_to_end(&mut Vec::new()).is_err(), "a file that was cut");
        // A megabyte of zeros in a thousand bytes, over and over.
        let mut bomb = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        (0..64).for_each(|_| bomb.write_all(&[0; 1 << 20]).unwrap());
        let mut from = unpacked(Cursor::new(bomb.finish().unwrap()), 1 << 20).unwrap();
        assert!(std::io::copy(&mut from, &mut std::io::sink()).is_err());
    }

    #[test]
    fn numbers() {
        assert_eq!(number(b"-12.5"), Some(-12.5));
        assert_eq!(number(b"1e3"), Some(1000.0));
        for bad in ["", "nan", "inf", "-infinity", "1,5", "1 000", "0x10", ":", "1e999", "--1"] {
            assert_eq!(number(bad.as_bytes()), None, "{bad}");
        }
    }
}
