//! Gói thư mục thành zip ngay lúc gửi: không nén, không cần file tạm, và biết trước độ dài để máy
//! nhận hiện được tiến độ.

use super::files::BLOCK;
use jiff::tz::TimeZone;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::path::PathBuf;
use std::time::SystemTime;

/// Một file trong gói.
#[derive(Clone, Debug)]
pub struct Piece {
    /// Chỗ của file trên máy này.
    pub path: PathBuf,
    /// Đường dẫn trong gói, các phần cách nhau bằng `/`.
    pub name: String,
    pub size: u64,
    pub time: SystemTime,
}

/// Trường 32 bit không chứa nổi thì ghi giá trị này, rồi ghi số thật ở phần mở rộng 64 bit.
const FULL: u32 = u32::MAX;
/// Tên viết bằng UTF-8, và mã kiểm tra nằm sau nội dung.
const FLAGS: u16 = 1 << 11 | 1 << 3;

struct Out<'a> {
    to: &'a mut dyn Write,
    at: u64,
}

impl Out<'_> {
    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.at += bytes.len() as u64;
        self.to.write_all(bytes)
    }
}

/// Độ dài của gói, tính từ tên và cỡ các file.
pub fn len(pieces: &[Piece]) -> u64 {
    let mut out = Out { to: &mut io::sink(), at: 0 };
    let skip = |piece: &Piece, out: &mut Out<'_>| {
        out.at += piece.size;
        Ok(0)
    };
    // Ghi vào hư không thì không hỏng được.
    pack(pieces, &mut out, skip).map_or(0, |()| out.at)
}

pub fn write(pieces: &[Piece], to: &mut dyn Write) -> io::Result<()> {
    pack(pieces, &mut Out { to, at: 0 }, |piece, out| {
        let mut file = File::open(&piece.path)?;
        let mut sum = crc32fast::Hasher::new();
        let mut block = vec![0; BLOCK];
        let mut left = piece.size;
        while left > 0 {
            let room = block.len().min(left.try_into().unwrap_or(usize::MAX));
            let n = file.read(&mut block[..room])?;
            if n == 0 {
                // File vừa bị cắt ngắn. Dừng để máy nhận biết là hỏng, còn hơn chép ra file sai.
                return Err(ErrorKind::UnexpectedEof.into());
            }
            sum.update(&block[..n]);
            out.put(&block[..n])?;
            left -= n as u64;
        }
        Ok(sum.finalize())
    })
}

fn pack(
    pieces: &[Piece],
    out: &mut Out<'_>,
    body: impl Fn(&Piece, &mut Out<'_>) -> io::Result<u32>,
) -> io::Result<()> {
    let short = |n: u64| u32::try_from(n).unwrap_or(FULL);
    let mut index = Vec::new();
    for piece in pieces {
        let start = out.at;
        let name = piece.name.as_bytes();
        let stamp = stamp(piece.time);
        let big = piece.size >= FULL.into();
        let size = if big { FULL } else { 0 };

        let mut head = vec![];
        head.extend(0x0403_4b50_u32.to_le_bytes());
        head.extend(version(big).to_le_bytes());
        head.extend(FLAGS.to_le_bytes());
        head.extend([0; 2]);
        head.extend(stamp);
        head.extend([0; 4]);
        head.extend(size.to_le_bytes());
        head.extend(size.to_le_bytes());
        head.extend((name.len() as u16).to_le_bytes());
        head.extend(if big { 20_u16 } else { 0 }.to_le_bytes());
        head.extend(name);
        if big {
            head.extend(extra(&[0, 0]));
        }
        out.put(&head)?;

        let sum = body(piece, out)?;
        let mut tail = vec![];
        tail.extend(0x0807_4b50_u32.to_le_bytes());
        tail.extend(sum.to_le_bytes());
        for _ in 0..2 {
            if big {
                tail.extend(piece.size.to_le_bytes());
            } else {
                tail.extend((piece.size as u32).to_le_bytes());
            }
        }
        out.put(&tail)?;

        let long: Vec<u64> =
            [piece.size, piece.size, start].into_iter().filter(|&n| n >= FULL.into()).collect();
        let extra = if long.is_empty() { vec![] } else { extra(&long) };
        index.extend(0x0201_4b50_u32.to_le_bytes());
        index.extend(version(!long.is_empty()).to_le_bytes());
        index.extend(version(!long.is_empty()).to_le_bytes());
        index.extend(FLAGS.to_le_bytes());
        index.extend([0; 2]);
        index.extend(stamp);
        index.extend(sum.to_le_bytes());
        index.extend(short(piece.size).to_le_bytes());
        index.extend(short(piece.size).to_le_bytes());
        index.extend((name.len() as u16).to_le_bytes());
        index.extend((extra.len() as u16).to_le_bytes());
        // Ghi chú, số đĩa và thuộc tính đều để trống.
        index.extend([0; 10]);
        index.extend(short(start).to_le_bytes());
        index.extend(name);
        index.extend(extra);
    }

    let (start, count) = (out.at, pieces.len() as u64);
    out.put(&index)?;
    let size = index.len() as u64;
    let mut end = vec![];
    if count >= u16::MAX.into() || start >= FULL.into() || size >= FULL.into() {
        let here = out.at;
        end.extend(0x0606_4b50_u32.to_le_bytes());
        end.extend(44_u64.to_le_bytes());
        end.extend(version(true).to_le_bytes());
        end.extend(version(true).to_le_bytes());
        end.extend([0; 8]);
        for n in [count, count, size, start] {
            end.extend(n.to_le_bytes());
        }
        end.extend(0x0706_4b50_u32.to_le_bytes());
        end.extend([0; 4]);
        end.extend(here.to_le_bytes());
        end.extend(1_u32.to_le_bytes());
    }
    let count = u16::try_from(count).unwrap_or(u16::MAX);
    end.extend(0x0605_4b50_u32.to_le_bytes());
    end.extend([0; 4]);
    end.extend(count.to_le_bytes());
    end.extend(count.to_le_bytes());
    end.extend(short(size).to_le_bytes());
    end.extend(short(start).to_le_bytes());
    end.extend([0; 2]);
    out.put(&end)
}

fn version(big: bool) -> u16 {
    if big { 45 } else { 20 }
}

fn extra(numbers: &[u64]) -> Vec<u8> {
    let mut extra = vec![1, 0];
    extra.extend((8 * numbers.len() as u16).to_le_bytes());
    extra.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    extra
}

/// Giờ và ngày theo kiểu MS-DOS, giờ địa phương, chính xác tới 2 giây.
fn stamp(time: SystemTime) -> [u8; 4] {
    let at = TimeZone::system().to_datetime(jiff::Timestamp::try_from(time).unwrap_or_default());
    let part = |n: i8, shift: u32| (n as u16) << shift;
    let year = (at.year().clamp(1980, 2107) - 1980) as u16;
    let clock = part(at.hour(), 11) | part(at.minute(), 5) | part(at.second().min(59) / 2, 0);
    let day = year << 9 | part(at.month(), 5) | part(at.day(), 0);
    let ([a, b], [c, d]) = (clock.to_le_bytes(), day.to_le_bytes());
    [a, b, c, d]
}

#[cfg(test)]
mod tests {
    use super::super::files::tests::Temp;
    use super::*;

    fn number(bytes: &[u8], at: usize, len: usize) -> u64 {
        bytes[at..at + len].iter().rev().fold(0, |all, &b| all << 8 | u64::from(b))
    }

    /// Đọc lại gói theo mục lục ở cuối, như các chương trình giải nén vẫn làm.
    fn read(zip: &[u8]) -> Vec<(String, Vec<u8>)> {
        let end = zip.len() - 22;
        assert_eq!(number(zip, end, 4), 0x0605_4b50);
        let mut at = number(zip, end + 16, 4) as usize;
        let mut files = vec![];
        for _ in 0..number(zip, end + 10, 2) {
            assert_eq!(number(zip, at, 4), 0x0201_4b50);
            let (size, name) = (number(zip, at + 24, 4) as usize, number(zip, at + 28, 2) as usize);
            let head = number(zip, at + 42, 4) as usize;
            assert_eq!(number(zip, head, 4), 0x0403_4b50);
            let start = head + 30 + number(zip, head + 26, 2) as usize;
            let content = &zip[start..start + size];
            assert_eq!(number(zip, at + 16, 4), u64::from(crc32fast::hash(content)));
            assert_eq!(number(zip, start + size, 4), 0x0807_4b50);
            let title = String::from_utf8(zip[at + 46..at + 46 + name].to_vec()).unwrap();
            files.push((title, content.to_vec()));
            at += 46 + name;
        }
        assert_eq!(at, end);
        files
    }

    #[test]
    fn a_folder_becomes_a_readable_zip_of_known_length() {
        let temp = Temp::new("zip");
        let files =
            [("Ảnh/Đà Lạt.txt", "sương mù".as_bytes()), ("rỗng.txt", b""), ("a.bin", &[7; 9])];
        let pieces: Vec<_> = files
            .iter()
            .enumerate()
            .map(|(i, (name, content))| {
                let path = temp.0.join(i.to_string());
                std::fs::write(&path, content).unwrap();
                let size = content.len() as u64;
                Piece { path, name: (*name).into(), size, time: SystemTime::now() }
            })
            .collect();
        let mut zip = vec![];
        write(&pieces, &mut zip).unwrap();
        assert_eq!(zip.len() as u64, len(&pieces));
        let wanted: Vec<_> =
            files.map(|(name, content)| (name.to_owned(), content.to_vec())).into();
        assert_eq!(read(&zip), wanted);
        assert_eq!(len(&[]), 22);

        // File ngắn đi trong lúc gửi thì dừng, không đệm cho đủ.
        std::fs::write(&pieces[2].path, "x").unwrap();
        assert!(write(&pieces, &mut io::sink()).is_err());
    }

    #[test]
    fn huge_files_use_64_bit_sizes() {
        let piece = |size| Piece {
            path: PathBuf::new(),
            name: "a".into(),
            size,
            time: SystemTime::UNIX_EPOCH,
        };
        let small = len(&[piece(0)]);
        let huge = u64::from(FULL);
        // Phần mở rộng ở hai đầu, số 8 byte ở đuôi, và mục lục 64 bit vì nó nằm quá mốc 4 GB.
        assert_eq!(len(&[piece(huge)]), small + huge + 20 + 8 + 20 + 76);
        assert_eq!(len(&[piece(huge - 1)]), small + huge - 1 + 76);
        let many = vec![piece(0); 70_000];
        assert_eq!(len(&many), 22 + 76 + 70_000 * (small - 22));
    }
}
