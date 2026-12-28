//! File các máy khác gửi tới.

use super::super::files::{self, Halt, Incoming};
use super::super::server::Line;
use super::{Hub, Id, State, Step, Tile, Trouble};
use eframe::egui::ColorImage;
use serde::Deserialize;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant, SystemTime};

/// Nhiều file nhất trong một lượt gửi từ trang web, và từ máy tính.
const MOST_PARTS: usize = 5000;
const MOST_FROM_MATE: usize = 50_000;
/// Nhớ chừng này lượt đã từ chối, để máy kia nối lại thì không gửi lại từ đầu.
const MOST_REFUSED: usize = 64;
/// Đang nhận mà không có thêm gì trong chừng này thì coi như máy kia đã bỏ.
pub const STALE: Duration = Duration::from_secs(600);
/// Máy tính đã quen thì sẽ quay lại gửi tiếp, có khi sau một đêm.
const STALE_MATE: Duration = Duration::from_secs(24 * 3600);
/// Giữa hai file của cùng một lượt.
const LULL: Duration = Duration::from_secs(3);

/// Một file mà máy kia sắp gửi.
#[derive(Clone, Debug, Deserialize)]
pub struct Declared {
    #[serde(default)]
    pub name: String,
    pub size: u64,
    /// Giờ sửa file, mili giây tính từ 1970.
    #[serde(default)]
    pub time: Option<u64>,
    /// Đường dẫn trong thư mục được gửi, kể cả tên file.
    #[serde(default)]
    pub path: Option<String>,
}

/// Vì sao không ghi tiếp được.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Lượt gửi này đã bị hủy.
    Gone,
    /// Người dùng chưa đồng ý nhận.
    Asking,
    /// Kết nối khác đang ghi. Kèm số byte đã nhận.
    Busy(u64),
    /// Đã nhận đủ.
    Full(u64),
    Trouble(Trouble),
}

enum Place {
    Waiting,
    /// Nhận dở, chờ khúc sau.
    Resting(Incoming),
    /// Một kết nối đang ghi.
    Busy(Line),
    Done,
    /// Máy kia không đọc được file này nên không gửi.
    Skipped,
}

struct Part {
    /// Vị trí thư mục chứa nó trong `Arrival::roots`.
    root: Option<usize>,
    path: PathBuf,
    size: u64,
    got: u64,
    time: Option<SystemTime>,
    place: Place,
}

struct Root {
    name: String,
    /// Thư mục thật, tạo khi file đầu tiên bên trong bắt đầu tới.
    made: Option<PathBuf>,
}

#[derive(Default)]
pub enum Thumb {
    #[default]
    Unseen,
    /// Không phải ảnh, hoặc đọc không được.
    Plain,
    Image(Arc<ColorImage>),
}

/// Một lượt gửi tới. Mã của file thứ `i` là `id + 1 + i`.
pub struct Arrival {
    pub id: Id,
    pub from: Option<Id>,
    /// Máy kia tự đặt, để hỏi lại mà không tạo thêm lượt mới.
    key: String,
    pub sender: String,
    name: String,
    folder: bool,
    parts: Vec<Part>,
    roots: Vec<Root>,
    /// Còn bao nhiêu file chưa xong, và tổng số byte.
    left: usize,
    size: u64,
    got: u64,
    pub step: Step,
    /// Lần cuối có thêm dữ liệu.
    moved: Instant,
    /// Những gì đã nhận xong, theo từng thứ người gửi đã chọn.
    pub paths: Arc<[PathBuf]>,
    pub thumb: Thumb,
}

impl Arrival {
    /// Thứ đã nhận từ lần mở app trước.
    pub fn kept(id: Id, sender: String, paths: Vec<PathBuf>) -> Self {
        let first = paths.first();
        let name = first.and_then(|p| p.file_name()).unwrap_or_default();
        Self {
            id,
            from: None,
            key: String::new(),
            sender,
            name: name.to_string_lossy().into_owned(),
            folder: first.is_some_and(|p| p.is_dir()),
            parts: vec![],
            roots: vec![],
            left: 0,
            size: 0,
            got: 0,
            step: Step::Done,
            moved: Instant::now(),
            paths: paths.into(),
            thumb: Thumb::Unseen,
        }
    }

    pub fn tile(&self) -> Tile {
        let all = self.roots.len() + self.parts.iter().filter(|p| p.root.is_none()).count();
        Tile {
            id: self.id,
            from: self.from,
            sender: self.sender.clone(),
            name: self.name.clone(),
            folder: self.folder,
            count: if self.step == Step::Done { self.paths.len() } else { all },
            size: self.size,
            got: self.got,
            step: self.step,
            paths: self.paths.clone(),
            thumb: match &self.thumb {
                Thumb::Image(image) => Some(image.clone()),
                _ => None,
            },
        }
    }

    fn index(&self, part: Id) -> Option<usize> {
        let index = part.checked_sub(self.id + 1)? as usize;
        (index < self.parts.len()).then_some(index)
    }

    /// Còn kết nối đang ghi.
    pub fn busy(&self) -> bool {
        self.step == Step::Running
            && (self.moved.elapsed() < LULL
                || self.parts.iter().any(|p| matches!(p.place, Place::Busy(_))))
    }

    /// Thêm một file đã xong hoặc bỏ qua. Hết file thì xong cả lượt.
    fn close(&mut self, folder: &Path) {
        self.left = self.left.saturating_sub(1);
        if self.left == 0 && self.step == Step::Running {
            self.paths = self.finished(folder).into();
            let empty = self.paths.is_empty();
            self.step = if empty { Step::Failed(Trouble::Lost) } else { Step::Done };
        }
    }

    /// Mọi thứ đã nhận xong, theo thứ tự người gửi chọn.
    fn finished(&self, folder: &Path) -> Vec<PathBuf> {
        let whole = |root: usize| {
            let mut inside = self.parts.iter().filter(|p| p.root == Some(root));
            inside.any(|p| matches!(p.place, Place::Done))
        };
        let roots = self.roots.iter().enumerate().filter(|(i, _)| whole(*i));
        let roots = roots.filter_map(|(_, root)| root.made.clone());
        let plain =
            self.parts.iter().filter(|p| p.root.is_none() && matches!(p.place, Place::Done));
        roots.chain(plain.map(|p| folder.join(&p.path))).collect()
    }
}

impl State {
    /// Dừng những lượt nhận thỏa `which`. Phần đã nhận đủ thì giữ lại.
    pub fn stop_arrivals(&mut self, which: impl Fn(&Arrival) -> bool) {
        let State { arrivals, wish, trash, .. } = self;
        for arrival in arrivals.iter_mut().filter(|a| a.open() && which(a)) {
            arrival.stop(&wish.folder, trash);
        }
        arrivals.retain(|a| a.step != Step::Done || !a.paths.is_empty());
    }

    /// Bỏ những lượt nhận mà máy kia không gửi tiếp.
    pub fn drop_stale(&mut self) -> bool {
        let State { arrivals, wish, trash, devices, .. } = self;
        let mate = |id: Option<Id>| devices.iter().any(|d| Some(d.id) == id && d.mate.is_some());
        let stale = |a: &&mut Arrival| {
            let patience = if mate(a.from) { STALE_MATE } else { STALE };
            a.open() && !a.busy() && a.moved.elapsed() > patience
        };
        let mut dropped = false;
        for arrival in arrivals.iter_mut().filter(stale) {
            arrival.fail(Trouble::Lost, &wish.folder, trash);
            dropped = true;
        }
        dropped
    }

    /// Người dùng không muốn nhận lượt này, dù máy kia có khai báo lại.
    fn refuse(&mut self, arrival: Id) {
        let one = self.arrivals.iter().find(|a| a.id == arrival && a.open());
        if let Some(key) = one.map(|a| a.key.clone()).filter(|key| !key.is_empty()) {
            self.refused.push(key);
            let old = self.refused.len().saturating_sub(MOST_REFUSED);
            self.refused.drain(..old);
        }
    }

    fn part(&mut self, device: Id, part: Id) -> Option<(&mut Arrival, usize)> {
        let mine = self.arrivals.iter_mut().filter(|a| a.from == Some(device));
        mine.filter_map(|a| a.index(part).map(|i| (a, i))).next()
    }
}

impl Arrival {
    pub fn open(&self) -> bool {
        matches!(self.step, Step::Waiting | Step::Running)
    }

    /// Phần nhận dở chuyển vào `trash` để luồng khác xóa, vì ở đây đang giữ khóa.
    fn stop(&mut self, folder: &Path, trash: &mut Vec<Incoming>) {
        for part in &mut self.parts {
            match std::mem::replace(&mut part.place, Place::Waiting) {
                Place::Done => part.place = Place::Done,
                Place::Skipped => {}
                Place::Busy(line) => line.cut(),
                Place::Resting(file) => trash.push(file),
                Place::Waiting => {}
            }
        }
        self.paths = self.finished(folder).into();
        self.step = Step::Done;
    }

    fn fail(&mut self, why: Trouble, folder: &Path, trash: &mut Vec<Incoming>) {
        self.stop(folder, trash);
        if self.paths.is_empty() {
            self.step = Step::Failed(why);
        }
    }
}

impl Hub {
    /// Máy kia báo sắp gửi những file này. Trả về mã của từng file, và có phải chờ đồng ý không.
    pub fn declare(
        &self,
        device: Id,
        key: &str,
        files: &[Declared],
    ) -> Result<(Id, Vec<Id>, bool), Refusal> {
        let mate = self.lock().mate(device).is_some();
        let most = if mate { MOST_FROM_MATE } else { MOST_PARTS };
        if files.is_empty() || files.len() > most {
            return Err(Refusal::Trouble(Trouble::Many));
        }
        let mut roots: Vec<Root> = Vec::new();
        let mut parts = Vec::new();
        for file in files {
            let path = files::clean_path(file.path.as_deref().unwrap_or(&file.name));
            let mut steps = path.components();
            let (first, rest) = (steps.next(), steps.as_path());
            let root = match first {
                Some(Component::Normal(name)) if !rest.as_os_str().is_empty() => {
                    let name = name.to_string_lossy();
                    Some(roots.iter().position(|r| r.name == name).unwrap_or_else(|| {
                        roots.push(Root { name: name.into_owned(), made: None });
                        roots.len() - 1
                    }))
                }
                _ => None,
            };
            let time = file.time.map(|ms| SystemTime::UNIX_EPOCH + Duration::from_millis(ms));
            let path = if root.is_some() { rest.to_owned() } else { path };
            parts.push(Part { root, path, size: file.size, got: 0, time, place: Place::Waiting });
        }
        self.change(|state| {
            let sender = state.device(device).ok_or(Refusal::Gone)?.name.clone();
            if state.refused.iter().any(|refused| refused == key) {
                return Err(Refusal::Gone);
            }
            let same = |a: &Arrival| a.from == Some(device) && !key.is_empty() && a.key == key;
            // Lần trước hỏng thì làm lại từ đầu.
            state.arrivals.retain(|a| !(same(a) && matches!(a.step, Step::Failed(_))));
            if let Some(old) = state.arrivals.iter().find(|a| same(a)) {
                let ids = (1..=old.parts.len() as Id).map(|i| old.id + i).collect();
                return Ok((old.id, ids, old.step == Step::Waiting));
            }
            let id = state.new_id();
            state.next += parts.len() as Id;
            let ids = (1..=parts.len() as Id).map(|i| id + i).collect();
            let ask = state.wish.ask;
            let name = match roots.first() {
                Some(root) => root.name.clone(),
                None => parts[0].path.to_string_lossy().into_owned(),
            };
            state.arrivals.push(Arrival {
                id,
                from: Some(device),
                key: key.to_owned(),
                sender,
                name,
                folder: !roots.is_empty(),
                left: parts.len(),
                size: parts.iter().map(|p| p.size).fold(0, u64::saturating_add),
                got: 0,
                parts,
                roots,
                step: if ask { Step::Waiting } else { Step::Running },
                moved: Instant::now(),
                paths: Arc::default(),
                thumb: Thumb::Unseen,
            });
            Ok((id, ids, ask))
        })
    }

    /// Người dùng đồng ý nhận hoặc từ chối.
    pub fn accept(&self, arrival: Id, yes: bool) {
        self.change(|state| {
            if !yes {
                state.refuse(arrival);
                state.arrivals.retain(|a| a.id != arrival || a.step != Step::Waiting);
            } else if let Some(one) = state.arrivals.iter_mut().find(|a| a.id == arrival)
                && one.step == Step::Waiting
            {
                one.step = Step::Running;
                one.moved = Instant::now();
            }
        });
    }

    /// Bỏ một ô khỏi hàng dưới. Đang nhận thì dừng lại; file đã nhận vẫn nằm trong thư mục.
    pub fn forget(&self, arrival: Id) {
        self.change(|state| {
            state.refuse(arrival);
            state.stop_arrivals(|a| a.id == arrival && a.step == Step::Running);
            state.arrivals.retain(|a| a.id != arrival);
        });
    }

    /// Máy kia tự hủy lượt gửi của nó.
    pub fn withdraw(&self, device: Id, arrival: Id) {
        self.change(|state| {
            state.stop_arrivals(|a| a.id == arrival && a.from == Some(device));
        });
    }

    /// Chỉ giữ những lượt mà máy kia còn đang gửi.
    pub fn keep_only(&self, device: Id, keys: &[String]) {
        let mut state = self.lock();
        let gone = |a: &Arrival| a.from == Some(device) && a.open() && !keys.contains(&a.key);
        if state.arrivals.iter().any(gone) {
            state.version += 1;
            state.stop_arrivals(gone);
            drop(state);
            self.bell.notify_all();
        }
    }

    /// Đợi người dùng đồng ý nhận. `false` là từ chối, hoặc cuộc gọi đã dứt.
    pub fn accepted(&self, arrival: Id, alive: &dyn Fn() -> bool) -> bool {
        let step = |state: &mut State| match state.arrivals.iter().find(|a| a.id == arrival) {
            Some(a) if a.step == Step::Waiting => None,
            found => Some(found.is_some()),
        };
        loop {
            let found = self.wait(Duration::from_secs(60), alive, step);
            if found.is_some() || !alive() {
                return found.unwrap_or(false);
            }
        }
    }

    /// Máy kia không gửi được file này. Các file khác vẫn nhận tiếp.
    pub fn skip(&self, device: Id, part: Id) {
        self.change(|state| {
            let folder = state.wish.folder.clone();
            let Some((arrival, index)) = state.part(device, part) else { return };
            let one = &mut arrival.parts[index];
            if arrival.step != Step::Running || matches!(one.place, Place::Done | Place::Skipped) {
                return;
            }
            let old = std::mem::replace(&mut one.place, Place::Skipped);
            arrival.size = arrival.size.saturating_sub(std::mem::take(&mut one.size));
            arrival.got = arrival.got.saturating_sub(std::mem::take(&mut one.got));
            arrival.close(&folder);
            if let Place::Resting(file) = old {
                state.trash.push(file);
            }
        });
    }

    /// Đã nhận tới đâu, để máy kia biết phải gửi tiếp từ đâu.
    pub fn received(&self, device: Id, part: Id) -> Result<u64, Refusal> {
        let mut state = self.lock();
        let (arrival, index) = state.part(device, part).ok_or(Refusal::Gone)?;
        let one = &arrival.parts[index];
        match (arrival.step, &one.place) {
            (Step::Waiting, _) => Err(Refusal::Asking),
            (Step::Failed(why), _) => Err(Refusal::Trouble(why)),
            (_, Place::Done | Place::Skipped) => Err(Refusal::Full(one.size)),
            (Step::Done, _) => Err(Refusal::Gone),
            (Step::Running, _) => Ok(one.got),
        }
    }

    /// Mượn file đang nhận để ghi tiếp ngoài khóa. Ghi xong phải trả bằng [`Hub::give_back`].
    pub fn take(&self, device: Id, part: Id, line: &Line) -> Result<Incoming, Refusal> {
        let end = Instant::now() + Duration::from_secs(2);
        let mut state = self.lock();
        let target = loop {
            let folder = state.wish.folder.clone();
            let Some((arrival, index)) = state.part(device, part) else {
                return Err(Refusal::Gone);
            };
            let one = &mut arrival.parts[index];
            match (arrival.step, &one.place) {
                (_, Place::Done | Place::Skipped) => return Err(Refusal::Full(one.size)),
                (Step::Running, _) => {}
                (Step::Waiting, _) => return Err(Refusal::Asking),
                (Step::Failed(why), _) => return Err(Refusal::Trouble(why)),
                (Step::Done, _) => return Err(Refusal::Gone),
            }
            match &one.place {
                Place::Busy(old) => {
                    // Đường cũ của chính máy này đã đứt mà chưa biết. Cắt hẳn để ghi tiếp ở đây.
                    old.cut();
                    let got = one.got;
                    if Instant::now() > end {
                        return Err(Refusal::Busy(got));
                    }
                    let turn = self.bell.wait_timeout(state, Duration::from_millis(100));
                    state = turn.unwrap_or_else(PoisonError::into_inner).0;
                }
                _ => {
                    let busy = Place::Busy(line.clone());
                    if let Place::Resting(file) = std::mem::replace(&mut one.place, busy) {
                        return Ok(file);
                    }
                    let (path, size) = (one.path.clone(), one.size);
                    let root = one.root.map(|i| (i, arrival.roots[i].name.clone()));
                    break (folder, root, path, size);
                }
            }
        };
        drop(state);
        self.create(device, part, target).map_err(|error| self.fail(device, part, &error))
    }

    fn create(
        &self,
        device: Id,
        part: Id,
        (folder, root, path, size): (PathBuf, Option<(usize, String)>, PathBuf, u64),
    ) -> io::Result<Incoming> {
        let folder = match root {
            None => folder,
            Some((index, name)) => {
                let _one = self.making.lock().unwrap_or_else(PoisonError::into_inner);
                let known = |state: &mut State| {
                    state.part(device, part).and_then(|(a, _)| a.roots[index].made.clone())
                };
                let made = known(&mut self.lock());
                match made {
                    Some(made) => made,
                    None => {
                        let made = files::new_folder(&folder, &name)?;
                        if let Some((arrival, _)) = self.lock().part(device, part) {
                            arrival.roots[index].made = Some(made.clone());
                        }
                        made
                    }
                }
            }
        };
        Incoming::new(folder.join(path), size)
    }

    /// Vừa ghi thêm `n` byte. Trả về `false` khi lượt gửi đã bị hủy.
    pub fn wrote(&self, device: Id, part: Id, n: u64) -> bool {
        let mut state = self.lock();
        state.version += 1;
        match state.part(device, part) {
            Some((arrival, index)) if arrival.step == Step::Running => {
                arrival.parts[index].got += n;
                arrival.got += n;
                arrival.moved = Instant::now();
                true
            }
            _ => false,
        }
    }

    /// Trả lại file sau khi ghi. Đủ rồi thì đặt tên thật cho nó. Trả về số byte đã nhận, và đã xong
    /// chưa.
    pub fn give_back(
        &self,
        device: Id,
        part: Id,
        file: Incoming,
        halt: Option<Halt>,
    ) -> Result<(u64, bool), Refusal> {
        if let Some(Halt::Disk(error)) = halt {
            drop(file);
            return Err(self.fail(device, part, &error));
        }
        let (got, full) = (file.got, file.full());
        let time = {
            let mut state = self.lock();
            let open = |(a, i): &(&mut Arrival, usize)| {
                a.step == Step::Running && !matches!(a.parts[*i].place, Place::Skipped)
            };
            let found = state.part(device, part).filter(open);
            let Some((arrival, index)) = found else {
                // Bị hủy trong lúc đang ghi. Thả khóa trước vì bỏ file là phải xóa trên đĩa.
                drop(state);
                drop(file);
                return Err(Refusal::Gone);
            };
            let one = &mut arrival.parts[index];
            one.got = got;
            if !full {
                one.place = Place::Resting(file);
                drop(state);
                self.bell.notify_all();
                return Ok((got, false));
            }
            one.time
        };
        let path = file.finish(time).map_err(|error| self.fail(device, part, &error))?;
        self.change(|state| {
            let folder = state.wish.folder.clone();
            let Some((arrival, index)) = state.part(device, part) else { return };
            arrival.parts[index].place = Place::Done;
            if arrival.parts[index].root.is_none() {
                if let ([_], Some(name)) = (&arrival.parts[..], path.file_name()) {
                    // Tên thật có thể đã thêm số vì trùng.
                    arrival.name = name.to_string_lossy().into_owned();
                }
                arrival.parts[index].path = path;
            }
            arrival.close(&folder);
        });
        Ok((got, true))
    }

    /// Lỗi ghi file: gửi lại cũng vô ích nên dừng cả lượt.
    fn fail(&self, device: Id, part: Id, error: &io::Error) -> Refusal {
        let why = match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Trouble::Full,
            _ => Trouble::Folder,
        };
        self.change(|state| {
            let mut trash = Vec::new();
            let folder = state.wish.folder.clone();
            if let Some((arrival, index)) = state.part(device, part) {
                // Đường này còn phải dùng để báo lỗi cho máy kia, nên đừng cắt.
                arrival.parts[index].place = Place::Waiting;
                arrival.fail(why, &folder, &mut trash);
                state.note = Some((why, Instant::now()));
            }
            state.trash.append(&mut trash);
        });
        Refusal::Trouble(why)
    }
}
