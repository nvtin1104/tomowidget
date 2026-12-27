//! Kéo file từ widget sang app khác bằng OLE, như kéo từ Explorer.

use super::Window;
use std::path::PathBuf;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_MOVE};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, ILCreateFromPathW, ILFree, SHCreateShellItemArrayFromIDLists, SHDoDragDrop,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONUP};
use windows::core::{HSTRING, Result};

impl Window {
    /// Kéo `paths` đi theo con trỏ, lúc nút trái đang được giữ. `done` chạy khi kéo xong.
    ///
    /// Hàm này chỉ trở về khi người dùng nhả chuột, và trong lúc đó mọi widget đứng yên: winit
    /// không vẽ được khi luồng của nó đang bận.
    ///
    /// App nhận tự quyết định chép hay chuyển, theo thói quen của Explorer. Ở đây không bao giờ
    /// xóa file gốc.
    pub fn drag_files(self, paths: &[PathBuf], done: fn()) {
        match data(paths) {
            Ok(Some(data)) => {
                // SAFETY: luồng này đã được winit bật OLE; HWND cũ chỉ làm các hàm trả lỗi.
                unsafe {
                    let effects = DROPEFFECT_COPY | DROPEFFECT_MOVE;
                    if let Err(e) = SHDoDragDrop(Some(self.hwnd()), &data, None, effects) {
                        eprintln!("không kéo được file: {e}");
                    }
                    // OLE giữ mất lần nhả chuột nên egui tưởng nút vẫn đang được nhấn.
                    let _ = PostMessageW(Some(self.hwnd()), WM_LBUTTONUP, WPARAM(0), LPARAM(0));
                }
            }
            Ok(None) => {}
            Err(e) => eprintln!("không đọc được file để kéo: {e}"),
        }
        done();
    }
}

/// Gói các file còn trên đĩa thành thứ mà Explorer và các app khác hiểu.
fn data(paths: &[PathBuf]) -> Result<Option<IDataObject>> {
    // SAFETY: mỗi danh sách ID được giải phóng đúng một lần, sau lần dùng cuối.
    unsafe {
        let ids: Vec<*const ITEMIDLIST> = paths
            .iter()
            .map(|path| ILCreateFromPathW(&HSTRING::from(path.as_path())).cast_const())
            .filter(|id| !id.is_null())
            .collect();
        if ids.is_empty() {
            return Ok(None);
        }
        let items = SHCreateShellItemArrayFromIDLists(&ids);
        for id in ids {
            ILFree(Some(id));
        }
        items?.BindToHandler(None, &BHID_DataObject).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoTaskMemFree, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    use windows::Win32::System::Ole::{CF_HDROP, OleInitialize};
    use windows::Win32::UI::Shell::{
        IShellItemArray, SHCreateShellItemArrayFromDataObject, SIGDN_FILESYSPATH,
    };

    /// Tên các file, đọc lại như một app nhận.
    fn names(data: &IDataObject) -> Vec<PathBuf> {
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        // SAFETY: tên do hệ thống cấp phát được trả lại sau khi đọc.
        unsafe {
            // App cũ chỉ hiểu dạng này.
            data.QueryGetData(&format).ok().unwrap();
            let items: IShellItemArray = SHCreateShellItemArrayFromDataObject(data).unwrap();
            let name = |i| {
                let name = items.GetItemAt(i).unwrap().GetDisplayName(SIGDN_FILESYSPATH).unwrap();
                let text = name.to_string().unwrap();
                CoTaskMemFree(Some(name.0.cast()));
                text.into()
            };
            (0..items.GetCount().unwrap()).map(name).collect()
        }
    }

    #[test]
    fn dragged_files_reach_other_apps_by_name() {
        // SAFETY: luồng của test này chưa dùng COM.
        unsafe { OleInitialize(None) }.unwrap();
        let folder = std::env::temp_dir().join(format!("tomo-keo-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("ảnh Đà Lạt")).unwrap();
        let folder = full(&folder);
        let paths = [folder.join("hợp đồng, bản 2.pdf"), folder.join("ảnh Đà Lạt")];
        std::fs::write(&paths[0], "x").unwrap();
        let gone = folder.join("đã xóa.txt");

        let all = [paths[0].clone(), gone.clone(), paths[1].clone()];
        assert_eq!(names(&data(&all).unwrap().unwrap()), paths);
        assert!(data(&[gone]).unwrap().is_none());
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Thư mục tạm có thể viết bằng tên ngắn kiểu `RUNNER~1`, còn Explorer trả về tên đầy đủ.
    fn full(folder: &std::path::Path) -> PathBuf {
        let full = folder.canonicalize().unwrap().to_string_lossy().into_owned();
        full.trim_start_matches(r"\\?\").into()
    }
}
