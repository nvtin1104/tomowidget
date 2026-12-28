//! Phát Wi-Fi bằng Wi-Fi Direct. Máy tính làm chủ một nhóm Wi-Fi Direct và cho máy đời cũ vào nhóm
//! như vào một bộ phát thường. Cách này không đụng tới mục Điểm phát sóng di động trong Cài đặt.

use super::{Air, PATIENCE, Snag, Step, TURN};
use std::net::Ipv4Addr;
use std::sync::mpsc;
use std::time::Instant;
use windows::Devices::WiFiDirect::{
    WiFiDirectAdvertisementPublisher as Publisher,
    WiFiDirectAdvertisementPublisherStatus as Status,
    WiFiDirectAdvertisementPublisherStatusChangedEventArgs as StatusArgs,
    WiFiDirectConnectionListener as Listener, WiFiDirectConnectionRequest as Request,
    WiFiDirectConnectionRequestedEventArgs as RequestArgs, WiFiDirectConnectionStatus,
    WiFiDirectDevice as Device, WiFiDirectError,
};
use windows::Foundation::TypedEventHandler;
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::core::{Error, HSTRING};

enum News {
    Status(Status, WiFiDirectError),
    Request(Request),
}

/// Một máy đang xin vào.
struct Coming {
    /// Bỏ lời xin đi là từ chối, nên giữ tới khi vào xong.
    _request: Request,
    /// Máy đó, khi đã vào xong.
    entry: Box<dyn Fn() -> Option<Result<Device, Error>>>,
}

impl Coming {
    fn new(request: Request) -> Result<Self, Error> {
        let entry = Device::FromIdAsync(&request.DeviceInformation()?.Id()?)?;
        // 0 là còn đang vào; xong hay lỗi thì `GetResults` nói rõ.
        let entry =
            move || entry.Status().map_or(true, |status| status.0 != 0).then(|| entry.GetResults());
        Ok(Self { _request: request, entry: Box::new(entry) })
    }
}

pub fn run(air: &Air, halted: &dyn Fn() -> bool, tell: &dyn Fn(Step)) -> Result<(), Snag> {
    let (tx, news) = mpsc::channel();
    let start = || -> Result<(Publisher, Listener), Error> {
        let publisher = Publisher::new()?;
        let words = tx.clone();
        publisher.StatusChanged(&TypedEventHandler::<Publisher, StatusArgs>::new(
            move |_, args| {
                let args = args.ok()?;
                let _ = words.send(News::Status(args.Status()?, args.Error()?));
                Ok(())
            },
        ))?;
        // Phải nghe trước khi phát, kẻo máy vào ngay lúc đầu bị bỏ lỡ.
        let listener = Listener::new()?;
        let words = tx.clone();
        listener.ConnectionRequested(&TypedEventHandler::<Listener, RequestArgs>::new(
            move |_, args| {
                let _ = words.send(News::Request(args.ok()?.GetConnectionRequest()?));
                Ok(())
            },
        ))?;
        let group = publisher.Advertisement()?;
        group.SetIsAutonomousGroupOwnerEnabled(true)?;
        let legacy = group.LegacySettings()?;
        legacy.SetIsEnabled(true)?;
        legacy.SetSsid(&HSTRING::from(&air.name))?;
        legacy.Passphrase()?.SetPassword(&HSTRING::from(&air.password))?;
        publisher.Start()?;
        Ok((publisher, listener))
    };
    let (publisher, _listener) = start().map_err(|e| {
        eprintln!("không phát được Wi-Fi: {e}");
        if e.code() == E_ACCESSDENIED { Snag::Denied } else { Snag::Radio }
    })?;
    let end = serve(&news, halted, tell);
    let _ = publisher.Stop();
    end
}

fn serve(
    news: &mpsc::Receiver<News>,
    halted: &dyn Fn() -> bool,
    tell: &dyn Fn(Step),
) -> Result<(), Snag> {
    let began = Instant::now();
    let mut open = false;
    let mut coming: Vec<Coming> = Vec::new();
    // Bỏ một máy khỏi đây là đuổi nó ra khỏi mạng.
    let mut inside: Vec<Device> = Vec::new();
    while !halted() {
        match news.recv_timeout(TURN) {
            Ok(News::Status(Status::Started, _)) => {
                if !std::mem::replace(&mut open, true) {
                    tell(Step::Open(None));
                }
            }
            Ok(News::Status(Status::Aborted | Status::Stopped, why)) => {
                return Err(match why {
                    WiFiDirectError::RadioNotAvailable => Snag::Radio,
                    WiFiDirectError::ResourceInUse => Snag::InUse,
                    _ => Snag::Broken,
                });
            }
            Ok(News::Request(request)) => {
                // Biết mật khẩu mới xin vào được, nên máy nào cũng cho vào.
                match Coming::new(request) {
                    Ok(one) => coming.push(one),
                    Err(e) => eprintln!("không cho máy vào Wi-Fi được: {e}"),
                }
            }
            _ => {}
        }
        if !open && began.elapsed() > PATIENCE {
            return Err(Snag::Broken);
        }
        let before = inside.len();
        coming.retain(|one| {
            let Some(entry) = (one.entry)() else { return true };
            match entry {
                Ok(device) => inside.push(device),
                Err(e) => eprintln!("máy kia không vào được Wi-Fi: {e}"),
            }
            false
        });
        let came = inside.len() > before;
        inside.retain(|device| {
            device.ConnectionStatus().is_ok_and(|s| s == WiFiDirectConnectionStatus::Connected)
        });
        if came || inside.len() != before {
            tell(Step::Inside(inside.len(), inside.last().and_then(|one| own(one).ok())));
        }
    }
    Ok(())
}

/// Địa chỉ của máy tính này ở đầu dây bên mình.
fn own(device: &Device) -> Result<Ipv4Addr, Error> {
    let name = device.GetConnectionEndpointPairs()?.GetAt(0)?.LocalHostName()?.CanonicalName()?;
    name.to_string_lossy().parse().map_err(|_| Error::empty())
}
