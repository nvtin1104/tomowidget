//! File gửi tới máy khác.

use super::super::files;
use super::super::zip::{self, Piece};
use super::{Hub, Id, State, Trouble};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

/// Lượt gửi đã xong vẫn nằm trong danh sách ở máy kia để tải lại, tới chừng này lượt.
const MOST_DONE: usize = 20;
/// Nhiều file nhất trong một thư mục được gửi.
const MOST_PIECES: usize = 50_000;

/// Những khoảng đã gửi. Trình tải của điện thoại có thể xin nhiều khoảng cùng lúc, hoặc xin lại.
#[derive(Default)]
struct Cover(Vec<(u64, u64)>);

impl Cover {
    fn add(&mut self, mut from: u64, mut to: u64) {
        self.0.retain(|&(a, b)| {
            let apart = b < from || a > to;
            if !apart {
                (from, to) = (from.min(a), to.max(b));
            }
            apart
        });
        self.0.push((from, to));
    }

    fn total(&self) -> u64 {
        self.0.iter().map(|(from, to)| to - from).sum()
    }
}

/// Một thứ người dùng đã thả vào: một file, hoặc cả một thư mục gửi dạng zip.
struct Row {
    name: String,
    folder: bool,
    pieces: Arc<[Piece]>,
    /// Số byte sẽ đi qua mạng.
    size: u64,
    cover: Cover,
    done: bool,
    /// File không còn đọc được.
    gone: bool,
}

/// Một lượt gửi, gồm những thứ được thả vào cùng lúc.
pub struct Offer {
    id: Id,
    pub to: Id,
    rows: Vec<Row>,
    /// Khi máy kia tải tất cả trong một gói: đã gửi và tổng số.
    bundle: Option<(u64, u64)>,
    /// Số kết nối đang tải.
    flights: u32,
    done: bool,
}

/// Thứ máy kia vừa xin tải.
pub struct Parcel {
    pub name: String,
    /// Gửi dạng zip, còn không thì đúng một file.
    pub zip: bool,
    rows: Vec<Arc<[Piece]>>,
    offer: Id,
    row: Option<usize>,
}

impl Parcel {
    /// Những file cần gửi, theo cỡ hiện tại. File đã mất thì bỏ qua. Hai thứ trùng tên thì thứ sau
    /// có thêm số.
    pub fn pieces(&self) -> Vec<Piece> {
        let mut used = HashSet::new();
        let mut all = Vec::new();
        for row in &self.rows {
            let Some(root) = row.first().and_then(|p| p.name.split('/').next()) else { continue };
            let mut names = (1..).map(|n| files::numbered(Path::new(root), n));
            let Some(name) = names.find(|name| used.insert(name.clone())) else { continue };
            for piece in row.iter() {
                let Ok(data) = fs::metadata(&piece.path) else { continue };
                let name = format!("{}{}", name.display(), &piece.name[root.len()..]);
                let time = data.modified().unwrap_or(piece.time);
                all.push(Piece { path: piece.path.clone(), name, size: data.len(), time });
            }
        }
        all
    }
}

/// Một kết nối đang tải.
pub struct Flight {
    hub: Arc<Hub>,
    offer: Id,
    /// `None` là gói gồm mọi thứ.
    row: Option<usize>,
}

impl Row {
    fn new(path: &Path) -> io::Result<Self> {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        let data = fs::metadata(path)?;
        let folder = data.is_dir();
        let (mut pieces, size, name) = (vec![], data.len(), files::clean(&name));
        let name = if folder {
            walk(path, &name, &mut pieces)?;
            name + ".zip"
        } else {
            // Mở thử để biết ngay nếu không có quyền đọc.
            File::open(path)?;
            let time = data.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            pieces.push(Piece { path: path.to_owned(), name: name.clone(), size, time });
            name
        };
        let size = if folder { zip::len(&pieces) } else { size };
        let cover = Cover::default();
        Ok(Self { name, folder, pieces: pieces.into(), size, cover, done: false, gone: false })
    }
}

/// Mọi file bên trong một thư mục. Không đi theo liên kết, vì chúng có thể trỏ vòng lại.
fn walk(folder: &Path, name: &str, pieces: &mut Vec<Piece>) -> io::Result<()> {
    let mut left = vec![(folder.to_owned(), name.to_owned())];
    while let Some((folder, name)) = left.pop() {
        for entry in fs::read_dir(&folder)?.flatten() {
            let Ok(data) = entry.metadata() else { continue };
            let name = format!("{name}/{}", files::clean(&entry.file_name().to_string_lossy()));
            if data.is_dir() {
                left.push((entry.path(), name));
            } else if data.is_file() {
                if pieces.len() >= MOST_PIECES {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                let time = data.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                pieces.push(Piece { path: entry.path(), name, size: data.len(), time });
            }
        }
    }
    Ok(())
}

impl Offer {
    /// Đã gửi bao nhiêu trên tổng số byte.
    fn progress(&self) -> (u64, u64) {
        let rows = || self.rows.iter().filter(|r| !r.gone);
        let sent: u64 = rows().map(|r| r.cover.total()).sum();
        let size: u64 = rows().map(|r| r.size).sum();
        match self.bundle {
            Some((part, whole)) => {
                let part = u128::from(size) * u128::from(part) / u128::from(whole.max(1));
                (sent.max(part as u64), size)
            }
            None => (sent, size),
        }
    }

    /// Như trang web ở máy kia nhìn thấy.
    pub fn page(&self) -> Value {
        let rows = self.rows.iter().map(|r| {
            json!({
                "name": r.name, "size": r.size, "folder": r.folder, "done": r.done, "gone": r.gone,
                "image": !r.folder && files::image_type(&r.name).is_some(),
            })
        });
        json!({ "id": self.id, "done": self.done, "rows": rows.collect::<Vec<_>>() })
    }
}

/// Phần đã gửi của mọi thứ đang đi tới một máy, và máy đó có đang tải không.
pub fn progress(offers: &[Offer], to: Id) -> (Option<f32>, bool) {
    let mine = || offers.iter().filter(|o| o.to == to && !o.done);
    let (sent, size) = mine().map(Offer::progress).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let part = if size == 0 { 0. } else { (sent as f64 / size as f64) as f32 };
    (mine().next().map(|_| part), mine().any(|o| o.flights > 0))
}

impl State {
    fn offer(&mut self, id: Id) -> Option<&mut Offer> {
        self.offers.iter_mut().find(|o| o.id == id)
    }

    /// Xong mọi thứ còn đọc được thì tính là xong cả lượt.
    fn settle(&mut self, id: Id) {
        let Some(offer) = self.offer(id) else { return };
        let to = offer.to;
        if !offer.done && offer.rows.iter().all(|r| r.done || r.gone) {
            offer.done = true;
            let sent = offer.rows.iter().any(|r| r.done);
            if let Some(device) = self.device(to).filter(|_| sent) {
                device.sent += 1;
            }
        }
        self.tell(to);
    }
}

impl Hub {
    /// Gửi các file hay thư mục này tới một máy.
    pub fn send(self: &Arc<Self>, paths: Vec<PathBuf>, to: Id) {
        let hub = self.clone();
        // Thư mục lớn hay ổ mạng có thể đọc lâu.
        std::thread::spawn(move || hub.offer(&paths, to));
    }

    pub fn offer(&self, paths: &[PathBuf], to: Id) {
        let rows: Vec<_> = paths.iter().filter_map(|path| Row::new(path).ok()).collect();
        self.change(|state| {
            if rows.len() < paths.len() {
                state.note = Some((Trouble::Missing, Instant::now()));
            }
            if rows.is_empty() || state.device(to).is_none() {
                return;
            }
            let id = state.new_id();
            state.offers.push(Offer { id, to, rows, bundle: None, flights: 0, done: false });
            let done = state.offers.iter().filter(|o| o.to == to && o.done);
            let done: Vec<_> = done.map(|o| o.id).collect();
            let old = &done[..done.len().saturating_sub(MOST_DONE)];
            state.offers.retain(|o| !old.contains(&o.id));
            state.tell(to);
        });
    }

    /// Thả file vào ô giữa. Rõ máy nhận thì gửi luôn, không thì giữ lại chờ chọn; chưa có máy nào
    /// thì hiện mã QR.
    pub fn drop_files(self: &Arc<Self>, paths: Vec<PathBuf>) {
        let (to, alone) = {
            let state = self.lock();
            let mut online = state.devices.iter().filter(|d| d.online);
            let to = match (online.next(), online.next(), &state.devices[..]) {
                (Some(one), None, _) | (None, None, [one]) => Some(one.id),
                _ => None,
            };
            (to, state.devices.is_empty() && state.link.is_none())
        };
        if let Some(to) = to {
            return self.send(paths, to);
        }
        self.change(|state| state.waiting.extend(paths));
        if alone {
            self.invite();
        }
    }

    /// Gửi những thứ đang chờ cho máy vừa được chọn.
    pub fn send_waiting(self: &Arc<Self>, to: Id) {
        let paths = self.change(|state| std::mem::take(&mut state.waiting));
        if !paths.is_empty() {
            self.send(paths, to);
        }
    }

    pub fn drop_waiting(&self) {
        self.change(|state| state.waiting.clear());
    }

    /// Máy vừa vào nhận luôn những thứ đang chờ.
    pub(super) fn welcome(self: &Arc<Self>, device: Id) {
        self.send_waiting(device);
    }

    /// Thôi gửi mọi thứ còn dở tới một máy.
    pub fn cancel_sending(&self, to: Id) {
        self.change(|state| {
            state.offers.retain(|o| o.to != to || o.done);
            state.tell(to);
        });
    }

    /// Máy kia bỏ một lượt gửi khỏi danh sách của nó.
    pub fn dismiss(&self, device: Id, offer: Id) {
        self.change(|state| {
            state.offers.retain(|o| o.id != offer || o.to != device);
            state.tell(device);
        });
    }

    /// Máy kia hỏi một thứ trong lượt gửi. `row` là `None` khi muốn tất cả trong một gói.
    pub fn parcel(&self, device: Id, id: Id, row: Option<usize>) -> Option<Parcel> {
        let mut state = self.lock();
        let offer = state.offer(id).filter(|o| o.to == device)?;
        let (name, zip, rows) = match row {
            Some(row) => {
                let row = offer.rows.get(row)?;
                (row.name.clone(), row.folder, vec![row.pieces.clone()])
            }
            None => {
                let rows = offer.rows.iter().filter(|r| !r.gone).map(|r| r.pieces.clone());
                ("TomoWidget.zip".to_owned(), true, rows.collect())
            }
        };
        Some(Parcel { name, zip, rows, offer: id, row })
    }

    /// Bắt đầu tải thật, để widget hiện tiến độ.
    pub fn depart(self: &Arc<Self>, parcel: &Parcel) -> Flight {
        self.change(|state| {
            if let Some(offer) = state.offer(parcel.offer) {
                offer.flights += 1;
            }
        });
        Flight { hub: self.clone(), offer: parcel.offer, row: parcel.row }
    }
}

impl Flight {
    /// Vừa gửi đoạn này trong `whole` byte. Trả về `false` khi lượt gửi đã bị hủy.
    pub fn sent(&self, from: u64, to: u64, whole: u64) -> bool {
        let mut state = self.hub.lock();
        state.version += 1;
        let Some(offer) = state.offer(self.offer) else { return false };
        match self.row {
            Some(row) => {
                let row = &mut offer.rows[row];
                // File có thể đã đổi cỡ từ lúc được thả vào.
                row.size = whole;
                row.cover.add(from, to);
            }
            None => offer.bundle = Some((to, whole)),
        }
        true
    }

    /// Đã gửi hết phần được xin.
    pub fn landed(&self, whole: u64) {
        self.hub.change(|state| {
            let Some(offer) = state.offer(self.offer) else { return };
            match self.row {
                Some(row) => {
                    let row = &mut offer.rows[row];
                    row.size = whole;
                    row.done |= row.cover.total() >= whole;
                }
                None => offer.rows.iter_mut().filter(|r| !r.gone).for_each(|r| r.done = true),
            }
            state.settle(self.offer);
        });
    }

    /// Không mở được file nữa.
    pub fn missing(&self) {
        self.hub.change(|state| {
            state.note = Some((Trouble::Missing, Instant::now()));
            if let Some(offer) = state.offer(self.offer)
                && let Some(row) = self.row
            {
                offer.rows[row].gone = true;
            }
            state.settle(self.offer);
        });
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        self.hub.change(|state| {
            if let Some(offer) = state.offer(self.offer) {
                offer.flights = offer.flights.saturating_sub(1);
                offer.bundle = offer.bundle.filter(|_| self.row.is_some());
            }
        });
    }
}
