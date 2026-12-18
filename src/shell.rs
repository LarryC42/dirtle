//! The Windows shell's own icon for a file or folder: an executable's embedded icon, a
//! document's type icon, the folder icon. Requests the largest size the shell offers (256 px).

use std::path::Path;

#[cfg(windows)]
thread_local! {
    /// The shell's icon calls need COM on the calling thread; each thread sets it up once.
    static COM: () = {
        // SAFETY: plain COM initialisation for this thread; an already-initialised thread reports
        // S_FALSE or RPC_E_CHANGED_MODE, which are both fine to ignore.
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
    };
}

/// RGBA pixels (width, height, bytes) of the shell icon for `path`, or None if unavailable.
#[cfg(windows)]
pub fn icon_rgba(path: &Path) -> Option<(usize, usize, Vec<u8>)> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{DeleteObject, HGDIOBJ};
    use windows::Win32::UI::Controls::ILD_TRANSPARENT;
    use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_SYSICONINDEX, SHGetFileInfoW, SHGetImageList, SHIL_JUMBO};
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};
    use windows::core::PCWSTR;

    COM.with(|_| ());
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: every call below is a documented Win32 call with arguments that stay valid for the call.
    unsafe {
        let mut info = SHFILEINFOW::default();
        // The shell occasionally fails a lookup on its first try; a short retry settles it.
        let mut found = false;
        for attempt in 0..3 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            let ok = SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                Default::default(),
                Some(&mut info),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_SYSICONINDEX,
            );
            if ok != 0 {
                found = true;
                break;
            }
        }
        if !found {
            return None;
        }
        // The jumbo (256 px) image list shares indices with the small lists.
        let list: windows::Win32::UI::Controls::IImageList = SHGetImageList(SHIL_JUMBO as i32).ok()?;
        let icon = list.GetIcon(info.iIcon, ILD_TRANSPARENT.0).ok()?;

        let mut ii = ICONINFO::default();
        let got = GetIconInfo(icon, &mut ii);
        let result = if got.is_ok() && !ii.hbmColor.is_invalid() {
            read_bitmap(ii.hbmColor, HWND::default(), &mut ii)
        } else {
            None
        };
        if !ii.hbmColor.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
        }
        if !ii.hbmMask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
        }
        let _ = DestroyIcon(icon);
        result
    }
}

#[cfg(windows)]
unsafe fn read_bitmap(
    bitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    _unused: windows::Win32::Foundation::HWND,
    _info: &mut windows::Win32::UI::WindowsAndMessaging::ICONINFO,
) -> Option<(usize, usize, Vec<u8>)> {
    use windows::Win32::Graphics::Gdi::{BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, GetDIBits, GetObjectW, HGDIOBJ, ReleaseDC};

    let mut bm = BITMAP::default();
    if unsafe { GetObjectW(HGDIOBJ(bitmap.0), std::mem::size_of::<BITMAP>() as i32, Some((&mut bm as *mut BITMAP).cast())) } == 0 {
        return None;
    }
    let (w, h) = (bm.bmWidth.max(1) as usize, bm.bmHeight.max(1) as usize);
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        // Negative height: rows top-down.
        biHeight: -(h as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: 0,
        ..Default::default()
        },
        ..Default::default()
    };
    let mut bgra = vec![0u8; w * h * 4];
    let hdc = unsafe { GetDC(None) };
    let lines = unsafe {
        GetDIBits(hdc, bitmap, 0, h as u32, Some(bgra.as_mut_ptr().cast()), &mut bmi, DIB_RGB_COLORS)
    };
    unsafe { ReleaseDC(None, hdc) };
    if lines == 0 {
        return None;
    }
    // BGRA -> RGBA. Icons without an alpha channel come back with alpha 0 everywhere; show them opaque.
    let any_alpha = bgra.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
    let mut rgba = Vec::with_capacity(bgra.len());
    for p in bgra.as_chunks::<4>().0 {
        rgba.extend_from_slice(&[p[2], p[1], p[0], if any_alpha { p[3] } else { 255 }]);
    }
    Some((w, h, rgba))
}

#[cfg(not(windows))]
pub fn icon_rgba(_path: &Path) -> Option<(usize, usize, Vec<u8>)> {
    None
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn notepad_has_a_shell_icon() {
        let (w, h, rgba) = super::icon_rgba(std::path::Path::new(r"C:\Windows\System32\notepad.exe")).expect("icon");
        assert!(w >= 32 && h >= 32, "size {w}x{h}");
        assert_eq!(rgba.len(), w * h * 4);
        assert!(rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 0), "icon is fully transparent");
    }
}

#[cfg(all(test, windows))]
mod doc_tests {
    #[test]
    fn document_and_folder_have_icons() {
        for p in [r"C:\Windows\win.ini", r"C:\Windows"] {
            let (w, h, rgba) = super::icon_rgba(std::path::Path::new(p)).unwrap_or_else(|| panic!("no icon for {p}"));
            assert!(w >= 16 && h >= 16 && rgba.len() == w * h * 4, "{p}: {w}x{h}");
        }
    }
}
