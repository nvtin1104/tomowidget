//! File gửi tới máy khác.

use super::super::dial::Session;
use super::super::files;
use super::super::zip::{self, Piece};
use super::{Hub, Id, State, Trouble, secret};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// Lượt gửi đã xong vẫn nằm trong danh sách ở máy kia để tải lại, tới chừng này lượt.
const MOST_DONE: usize = 20;
/// Nhiều file nhất trong một thư mục được gửi.
const MOST_PIECES: usize = 50_000;
/// Số lượt cùng gửi một lúc tới một máy tính.
const TOGETHER: usize = 3;
/// Giữa hai file nhỏ có lúc không kết nối nào chạy, nhưng lượt gửi thì vẫn đang đi.
const LULL: Duration = Duration::from_millis(1500);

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

/// Một thứ người dùng đã thả vào: một file, hoặc cả một thư mục. Trình duyệt chỉ nhận được từng
/// file, nên thư mục gửi cho nó là một file zip. Máy tính thì nhận nguyên cả thư mục.
struct Row {
    name: String,
    folder: bool,
    pieces: Arc<[Piece]>,
    /// Khi gửi từng file một: chỗ bắt đầu của mỗi file nếu xếp chúng nối nhau.
    starts: Vec<u64>,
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
    /// Gửi cho máy tính, từng file một.
    direct: bool,
    /// Không trùng với lượt gửi nào khác, kể cả của lần mở app trước, để nối lại đúng chỗ dở.
    pub key: String,
    /// Danh sách file đã báo cho máy kia nên không được đổi nữa.
    frozen: bool,
    /// Một luồng ở máy này đang đẩy sang.
    claimed: bool,
    /// Máy kia đang chờ người dùng của nó đồng ý.
    asked: bool,
    moved: Option<Instant>,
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
    /// Một file trong lượt gửi cho máy tính.
    piece: Option<usize>,
}

impl Parcel {
    /// Những file cần gửi, theo cỡ hiện tại. File đã mất thì bỏ qua.
    pub fn pieces(&self) -> Vec<Piece> {
        refresh(&self.rows).concat()
    }

    /// Máy tính đã biết trước cỡ và giờ của file, nên file đổi đi rồi thì không gửi nữa.
    pub fn stands(&self, size: u64, time: SystemTime) -> bool {
        let told = self.piece.and_then(|piece| self.rows[0].get(piece));
        told.is_none_or(|piece| piece.size == size && piece.time == time)
    }

    pub fn path(&self) -> Option<&Path> {
        self.rows.first()?.get(self.piece.unwrap_or(0)).map(|piece| piece.path.as_path())
    }
}

/// Cỡ và giờ hiện tại của từng file, bỏ những file đã mất. Hai thứ trùng tên thì thứ sau có thêm số.
fn refresh(rows: &[Arc<[Piece]>]) -> Vec<Vec<Piece>> {
    let mut used = HashSet::new();
    let fresh = rows.iter().map(|row| {
        let Some(root) = row.first().and_then(|p| p.name.split('/').next()) else { return vec![] };
        let mut names = (1..).map(|n| files::numbered(Path::new(root), n));
        let name = names.find(|name| used.insert(name.clone())).unwrap_or_default();
        let pieces = row.iter().filter_map(|piece| {
            let data = fs::metadata(&piece.path).ok()?;
            let name = format!("{}{}", name.display(), &piece.name[root.len()..]);
            let time = data.modified().unwrap_or(piece.time);
            Some(Piece { path: piece.path.clone(), name, size: data.len(), time })
        });
        pieces.collect()
    });
    fresh.collect()
}

/// Một file trong lượt gửi cho máy tính.
pub struct Item {
    pub row: usize,
    pub piece: usize,
    pub file: Piece,
}

impl Item {
    /// Như máy kia cần biết trước khi nhận.
    pub fn declare(&self) -> Value {
        let time = self.file.time.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let time = time.as_millis() as u64;
        json!({
            "path": self.file.name, "size": self.file.size, "time": time,
            "row": self.row, "piece": self.piece,
        })
    }
}

/// Mọi file của một lượt gửi cho máy tính. Hỏi lại bao nhiêu lần cũng ra cùng một danh sách.
pub struct Load {
    pub key: String,
    pub items: Vec<Item>,
    /// Đã báo danh sách này một lần, nên máy kia có thể đang giữ phần nhận dở.
    pub again: bool,
}

/// Một kết nối đang tải.
pub struct Flight {
    hub: Arc<Hub>,
    offer: Id,
    /// `None` là gói gồm mọi thứ.
    row: Option<usize>,
    piece: Option<usize>,
}

impl Row {
    fn new(path: &Path, direct: bool) -> io::Result<Self> {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        let data = fs::metadata(path)?;
        let folder = data.is_dir();
        let (mut pieces, size, name) = (vec![], data.len(), files::clean(&name));
        let name = if folder {
            walk(path, &name, &mut pieces)?;
            if direct && pieces.is_empty() {
                return Err(io::ErrorKind::NotFound.into());
            }
            if direct { name } else { name + ".zip" }
        } else {
            // Mở thử để biết ngay nếu không có quyền đọc.
            File::open(path)?;
            let time = data.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            pieces.push(Piece { path: path.to_owned(), name: name.clone(), size, time });
            name
        };
        let size = if folder { zip::len(&pieces) } else { size };
        let mut row = Self {
            name,
            folder,
            pieces: Arc::default(),
            starts: vec![],
            size,
            cover: Cover::default(),
            done: false,
            gone: false,
        };
        if direct {
            row.line_up(pieces);
        } else {
            row.pieces = pieces.into();
        }
        Ok(row)
    }

    /// Xếp các file nối nhau để đếm phần đã gửi.
    fn line_up(&mut self, pieces: Vec<Piece>) {
        self.size = 0;
        self.starts.clear();
        for piece in &pieces {
            self.starts.push(self.size);
            self.size += piece.size;
        }
        (self.pieces, self.gone) = (pieces.into(), false);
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
        json!({ "id": self.id, "key": self.key, "done": self.done, "rows": rows.collect::<Vec<_>>() })
    }
}

/// Việc gửi tới một máy.
#[derive(Default)]
pub struct Sending {
    /// Phần đã đi của mọi thứ. `None` khi không gửi gì.
    pub part: Option<f32>,
    /// Đang có dữ liệu chạy.
    pub running: bool,
    /// Máy kia đang chờ người dùng của nó đồng ý.
    pub asked: bool,
}

pub fn progress(offers: &[Offer], to: Id) -> Sending {
    let mine = || offers.iter().filter(|o| o.to == to && !o.done);
    let (sent, size) = mine().map(Offer::progress).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let part = if size == 0 { 0. } else { (sent as f64 / size as f64) as f32 };
    let lull = |o: &Offer| o.direct && o.moved.is_some_and(|at| at.elapsed() < LULL);
    let running = mine().any(|o| o.flights > 0 || lull(o));
    let asked = !running && mine().any(|o| o.asked);
    Sending { part: mine().next().map(|_| part), running, asked }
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
        let direct = self.lock().device(to).is_some_and(|d| d.mate.is_some());
        let rows = paths.iter().filter_map(|path| Row::new(path, direct).ok());
        let rows: Vec<_> = rows.collect();
        self.change(|state| {
            if rows.len() < paths.len() {
                state.note = Some((Trouble::Missing, Instant::now()));
            }
            if rows.is_empty() || state.device(to).is_none() {
                return;
            }
            let id = state.new_id();
            state.offers.push(Offer {
                id,
                to,
                direct,
                key: secret(20),
                frozen: false,
                claimed: false,
                asked: false,
                moved: None,
                rows,
                bundle: None,
                flights: 0,
                done: false,
            });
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
                (Some(one), None, _) => Some(one.id),
                // Điện thoại vừa tắt màn hình thì lát nữa nó tự lấy. Máy tính đang vắng thì chưa
                // chắc người dùng muốn gửi cho nó.
                (None, None, [one]) if one.mate.is_none() => Some(one.id),
                _ => None,
            };
            let alone = state.devices.iter().all(|d| d.mate.is_some() && !d.online);
            (to, alone && state.code.is_none())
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
        Some(Parcel { name, zip, rows, offer: id, row, piece: None })
    }

    /// Máy tính hỏi một file trong lượt gửi.
    pub fn piece(&self, device: Id, id: Id, row: usize, piece: usize) -> Option<Parcel> {
        let mut state = self.lock();
        let offer = state.offer(id).filter(|o| o.to == device && o.direct)?;
        offer.asked = false;
        let one = offer.rows.get(row).filter(|r| piece < r.pieces.len())?;
        let (name, rows) = (one.name.clone(), vec![one.pieces.clone()]);
        Some(Parcel { name, zip: false, rows, offer: id, row: Some(row), piece: Some(piece) })
    }

    /// Bắt đầu tải thật, để widget hiện tiến độ.
    pub fn depart(self: &Arc<Self>, parcel: &Parcel) -> Flight {
        self.change(|state| {
            if let Some(offer) = state.offer(parcel.offer) {
                offer.flights += 1;
            }
        });
        Flight { hub: self.clone(), offer: parcel.offer, row: parcel.row, piece: parcel.piece }
    }

    // ------------------------------------------------------------ gửi cho máy tính

    /// Mọi file của một lượt gửi, để báo cho máy kia.
    pub fn load(&self, device: Id, id: Id) -> Option<Load> {
        let (rows, frozen) = {
            let mut state = self.lock();
            let offer = state.offer(id).filter(|o| o.to == device && o.direct && !o.done)?;
            (offer.rows.iter().map(|r| r.pieces.clone()).collect::<Vec<_>>(), offer.frozen)
        };
        // Từ lúc thả vào tới giờ file có thể đã đổi, vì máy kia có khi vắng mặt rất lâu.
        let fresh = if frozen { vec![] } else { refresh(&rows) };
        let count = |rows: &[Arc<[Piece]>]| rows.iter().map(|r| r.len()).sum::<usize>();
        self.change(|state| {
            let offer = state.offer(id)?;
            let mut lost = false;
            if !offer.frozen {
                let left = fresh.iter().map(Vec::len).sum::<usize>();
                lost = left < count(&rows);
                offer.frozen = true;
                offer.rows.iter_mut().zip(fresh).for_each(|(row, new)| row.line_up(new));
            }
            let rows = offer.rows.iter().enumerate();
            let items = rows.flat_map(|(row, one)| {
                let pieces = one.pieces.iter().cloned().enumerate();
                pieces.map(move |(piece, file)| Item { row, piece, file })
            });
            let load = Load { key: offer.key.clone(), items: items.collect(), again: frozen };
            if lost {
                state.note = Some((Trouble::Missing, Instant::now()));
            }
            Some(load)
        })
    }

    /// Đợi tới khi có gì cần đẩy sang máy này, và giữ chỗ cho nơi gọi. `None` là cuộc gọi đã dứt.
    pub fn next_push(&self, device: Id, session: &Session) -> Option<Id> {
        let next = |state: &mut State| {
            if session.over() {
                return Some(None);
            }
            let mine = state.offers.iter_mut().filter(|o| o.to == device && !o.done);
            let (mut free, mut busy) = (None, 0);
            for offer in mine {
                if offer.claimed {
                    busy += 1;
                } else if free.is_none() {
                    free = Some(offer);
                }
            }
            let offer = free.filter(|_| busy < TOGETHER)?;
            offer.claimed = true;
            Some(Some(offer.id))
        };
        loop {
            if let Some(found) = self.wait(Duration::from_secs(60), &|| !session.over(), next) {
                return found;
            }
        }
    }

    /// Thôi giữ chỗ. Chưa xong thì lần sau gửi tiếp từ chỗ dở.
    pub fn let_go(&self, offer: Id) {
        self.change(|state| {
            if let Some(offer) = state.offer(offer) {
                offer.claimed = false;
            }
        });
    }

    /// Lượt gửi này còn không, hay người dùng đã hủy.
    pub fn offers(&self, offer: Id) -> bool {
        self.lock().offer(offer).is_some_and(|o| !o.done)
    }

    /// Những lượt gửi còn dở tới một máy.
    pub fn keys(&self, device: Id) -> Vec<String> {
        let state = self.lock();
        let open = state.offers.iter().filter(|o| o.to == device && !o.done);
        open.map(|o| o.key.clone()).collect()
    }

    /// Máy kia đang hỏi người dùng của nó.
    pub fn asked(&self, device: Id, offer: Id, asked: bool) {
        self.change(|state| {
            if let Some(offer) = state.offer(offer).filter(|o| o.to == device) {
                offer.asked = asked;
            }
        });
    }

    /// Một đoạn của một file vừa đi. Trả về `false` khi lượt gửi đã bị hủy.
    pub fn sent(&self, offer: Id, item: (usize, usize), from: u64, to: u64) -> bool {
        let mut state = self.lock();
        state.version += 1;
        let Some(offer) = state.offer(offer).filter(|o| !o.done) else { return false };
        offer.moved = Some(Instant::now());
        offer.asked = false;
        let row = &mut offer.rows[item.0];
        let start = row.starts[item.1];
        row.cover.add(start + from, start + to);
        true
    }

    /// Máy kia đã nhận xong mọi thứ. `lost` là có file không đọc được nên phải bỏ qua.
    pub fn delivered(&self, device: Id, id: Id, lost: bool) {
        self.change(|state| {
            let Some(offer) = state.offer(id).filter(|o| o.to == device && o.direct) else {
                return;
            };
            offer.rows.iter_mut().for_each(|row| row.done = true);
            state.settle(id);
            if lost {
                state.note = Some((Trouble::Missing, Instant::now()));
            }
        });
    }

    /// Lượt gửi này không đi được.
    pub fn undelivered(&self, device: Id, id: Id, why: Trouble) {
        self.change(|state| {
            let before = state.offers.len();
            state.offers.retain(|o| o.id != id || o.to != device || !o.direct);
            if state.offers.len() < before {
                state.note = Some((why, Instant::now()));
                state.tell(device);
            }
        });
    }
}

impl Flight {
    /// Vừa gửi đoạn này trong `whole` byte. Trả về `false` khi lượt gửi đã bị hủy.
    pub fn sent(&self, from: u64, to: u64, whole: u64) -> bool {
        if let (Some(row), Some(piece)) = (self.row, self.piece) {
            return self.hub.sent(self.offer, (row, piece), from, to);
        }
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
        if self.piece.is_some() {
            // Máy tính báo lại khi đã cất xong, chắc hơn là đếm số byte đã ghi ra mạng.
            return;
        }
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
        if self.piece.is_some() {
            return;
        }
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
