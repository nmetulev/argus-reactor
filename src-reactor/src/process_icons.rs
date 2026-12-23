//! Real Windows executable icon extractor (16x16 32-bit BGRA BMP) cached per executable path
//! for `windows_reactor::Image::source_data(EncodedImage)`.

use std::collections::{HashMap, VecDeque};
use std::mem::{size_of, zeroed};

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    ReleaseDC,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGetFileInfoW};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};
use windows::core::PCWSTR;
use windows_reactor::EncodedImage;

const ICON_CACHE_CAP: usize = 64;

pub struct ProcessIconCache {
    map: HashMap<String, Option<EncodedImage>>,
    order: VecDeque<String>,
}

impl Default for ProcessIconCache {
    fn default() -> Self {
        Self {
            map: HashMap::with_capacity(ICON_CACHE_CAP),
            order: VecDeque::with_capacity(ICON_CACHE_CAP),
        }
    }
}

impl ProcessIconCache {
    pub fn get_cached(&self, exe_path: &str) -> Option<EncodedImage> {
        self.map.get(exe_path).and_then(|v| v.clone())
    }

    pub fn get_or_extract(&mut self, exe_path: &str) -> Option<EncodedImage> {
        if let Some(cached) = self.map.get(exe_path).cloned() {
            if let Some(pos) = self.order.iter().position(|k| k == exe_path) {
                self.order.remove(pos);
                self.order.push_back(exe_path.to_owned());
            }
            return cached;
        }
        let img = extract_exe_icon_bmp(exe_path).map(EncodedImage::new);
        while self.order.len() >= ICON_CACHE_CAP {
            if let Some(evict) = self.order.pop_front() {
                self.map.remove(&evict);
            }
        }
        self.order.push_back(exe_path.to_owned());
        self.map.insert(exe_path.to_owned(), img.clone());
        img
    }

    /// Pre-warms icons for visible processes in a snapshot (capped per tick to avoid UI stalls).
    pub fn warm_paths<'a>(&mut self, paths: impl IntoIterator<Item = &'a str>, budget: usize) {
        let mut extracted = 0usize;
        for path in paths {
            if extracted >= budget {
                break;
            }
            if !self.map.contains_key(path) {
                let _ = self.get_or_extract(path);
                extracted += 1;
            }
        }
    }
}

fn extract_exe_icon_bmp(path: &str) -> Option<Vec<u8>> {
    if path.is_empty() {
        return None;
    }
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let mut sfi: SHFILEINFOW = zeroed();
        let ok = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut sfi),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_SMALLICON,
        );
        if ok == 0 || sfi.hIcon.is_invalid() {
            return None;
        }
        let hicon = sfi.hIcon;
        let mut ii: ICONINFO = zeroed();
        if GetIconInfo(hicon, &mut ii).is_err() {
            let _ = DestroyIcon(hicon);
            return None;
        }
        let hbm_color = ii.hbmColor;
        let hbm_mask = ii.hbmMask;
        let mut result = None;

        if !hbm_color.is_invalid() {
            let w: i32 = 16;
            let h: i32 = 16;
            let mut bi: BITMAPINFO = zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB.0;

            let pixel_bytes = (w * h * 4) as usize;
            let mut pixels = vec![0u8; pixel_bytes];
            let hdc = GetDC(None);
            if !hdc.is_invalid() {
                let lines = GetDIBits(
                    hdc,
                    hbm_color,
                    0,
                    h as u32,
                    Some(pixels.as_mut_ptr().cast()),
                    &mut bi,
                    DIB_RGB_COLORS,
                );
                ReleaseDC(None, hdc);

                if lines > 0 {
                    let file_size = (54 + pixel_bytes) as u32;
                    let mut bmp = Vec::with_capacity(file_size as usize);
                    bmp.extend_from_slice(b"BM");
                    bmp.extend_from_slice(&file_size.to_le_bytes());
                    bmp.extend_from_slice(&0u32.to_le_bytes());
                    bmp.extend_from_slice(&54u32.to_le_bytes());
                    bmp.extend_from_slice(&40u32.to_le_bytes());
                    bmp.extend_from_slice(&w.to_le_bytes());
                    bmp.extend_from_slice(&h.to_le_bytes());
                    bmp.extend_from_slice(&1u16.to_le_bytes());
                    bmp.extend_from_slice(&32u16.to_le_bytes());
                    bmp.extend_from_slice(&0u32.to_le_bytes());
                    bmp.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
                    bmp.extend_from_slice(&0i32.to_le_bytes());
                    bmp.extend_from_slice(&0i32.to_le_bytes());
                    bmp.extend_from_slice(&0u32.to_le_bytes());
                    bmp.extend_from_slice(&0u32.to_le_bytes());
                    bmp.extend_from_slice(&pixels);
                    result = Some(bmp);
                }
            }
        }

        if !hbm_color.is_invalid() {
            let _ = DeleteObject(hbm_color.into());
        }
        if !hbm_mask.is_invalid() {
            let _ = DeleteObject(hbm_mask.into());
        }
        let _ = DestroyIcon(hicon);
        result
    }
}
