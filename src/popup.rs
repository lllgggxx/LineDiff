//! Keep native popup navigation, with owner-drawn items in the dark theme.
//! TrackPopupMenu dispatches synchronous callbacks while App is borrowed.
use super::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED, ODT_MENU};

struct Row {
    id: usize,
    label: String,
    flags: u32,
}
#[derive(Default)]
pub(super) struct Menu {
    rows: Vec<Row>,
}
struct Style {
    rows: Vec<Row>,
    dpi: i32,
    face: HFONT,
    width: u32,
}
thread_local! { static CURRENT:RefCell<Option<Style>> = const {RefCell::new(None)}; }

impl Menu {
    pub fn add(&mut self, id: usize, label: &str, flags: u32) {
        self.rows.push(Row {
            id,
            label: label.to_owned(),
            flags,
        });
    }
    pub unsafe fn show(self, h: HWND) -> i32 {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        let mut brush = null_mut();
        if dark() {
            brush = CreateSolidBrush(rgb(0xf7f8fa));
            SetMenuInfo(
                menu,
                &MENUINFO {
                    cbSize: size_of::<MENUINFO>() as _,
                    fMask: MIM_BACKGROUND,
                    hbrBack: brush,
                    ..Default::default()
                },
            );
            for (i, r) in self.rows.iter().enumerate() {
                let flags = if r.flags == MF_SEPARATOR {
                    MF_DISABLED
                } else {
                    r.flags
                };
                // Only an index is passed to the native menu, never a borrowed string.
                AppendMenuW(menu, flags | MF_OWNERDRAW, r.id, (i + 1) as *const u16);
            }
            let dpi = GetDpiForWindow(h) as i32;
            let face = font(
                tr("Microsoft YaHei UI", "Segoe UI"),
                (14 * dpi + 48) / 96,
                false,
            );
            let dc = GetDC(h);
            let old = SelectObject(dc, face);
            let mut left = 0;
            let mut right = 0;
            for r in &self.rows {
                let (label, key) = r.label.split_once('\t').unwrap_or((&r.label, ""));
                for (text, max) in [(label, &mut left), (key, &mut right)] {
                    let buf = wide(text);
                    let mut sz = SIZE::default();
                    GetTextExtentPoint32W(dc, buf.as_ptr(), buf.len() as i32 - 1, &mut sz);
                    *max = (*max).max(sz.cx);
                }
            }
            SelectObject(dc, old);
            ReleaseDC(h, dc);
            let width = (left + right + 70 * dpi / 96).clamp(175 * dpi / 96, 580 * dpi / 96) as u32;
            CURRENT.replace(Some(Style {
                rows: self.rows,
                dpi,
                face,
                width,
            }));
        } else {
            for r in self.rows {
                AppendMenuW(
                    menu,
                    r.flags,
                    r.id,
                    wide(&r.label.replace('&', "&&")).as_ptr(),
                );
            }
        }
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            h,
            null(),
        );
        DestroyMenu(menu);
        if let Some(s) = CURRENT.take() {
            DeleteObject(s.face);
        }
        if !brush.is_null() {
            DeleteObject(brush);
        }
        id
    }
}
pub(super) unsafe fn paint(msg: u32, l: isize) -> bool {
    CURRENT.with_borrow(|slot| {
        let Some(s) = slot else {
            return false;
        };
        let px = |n: i32| (n * s.dpi + 48) / 96;
        if msg == WM_MEASUREITEM {
            let m = &mut *(l as *mut MEASUREITEMSTRUCT);
            if m.CtlType != ODT_MENU {
                return false;
            }
            let Some(r) = s.rows.get(m.itemData.wrapping_sub(1)) else {
                return false;
            };
            m.itemWidth = s.width;
            m.itemHeight = px(if r.flags == MF_SEPARATOR { 9 } else { 27 }) as u32;
            return true;
        }
        let d = &*(l as *const DRAWITEMSTRUCT);
        if d.CtlType != ODT_MENU {
            return false;
        }
        let Some(r) = s.rows.get(d.itemData.wrapping_sub(1)) else {
            return false;
        };
        let dc = d.hDC;
        let old = SaveDC(dc);
        let off = r.flags & (MF_GRAYED | MF_DISABLED) != 0;
        let hover = !off && d.itemState & ODS_SELECTED != 0 && r.flags != MF_SEPARATOR;
        let mut rect = d.rcItem;
        let brush = GetStockObject(DC_BRUSH);
        SetDCBrushColor(dc, rgb(if hover { 0xe0ecff } else { 0xf7f8fa }));
        FillRect(dc, &rect, brush);
        if r.flags == MF_SEPARATOR {
            rect.left += px(9);
            rect.right -= px(9);
            rect.top = (rect.top + rect.bottom) / 2;
            rect.bottom = rect.top + 1;
            SetDCBrushColor(dc, rgb(0xd8dbe2));
            FillRect(dc, &rect, brush);
        } else {
            SetBkMode(dc, TRANSPARENT as _);
            SelectObject(dc, s.face);
            let draw = |text: &str, mut area: RECT, color: u32, flags: u32| {
                SetTextColor(dc, rgb(if off { 0xa9afbb } else { color }));
                DrawTextW(
                    dc,
                    wide(text).as_ptr(),
                    -1,
                    &mut area,
                    DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | flags,
                );
            };
            if r.flags & MF_CHECKED != 0 {
                let mut mark = rect;
                mark.right = rect.left + px(27);
                draw("✓", mark, 0x235fba, DT_CENTER);
            }
            rect.left += px(27);
            rect.right -= px(16);
            let (label, key) = r.label.split_once('\t').unwrap_or((&r.label, ""));
            if !key.is_empty() {
                draw(key, rect, 0x617087, DT_RIGHT);
            }
            draw(label, rect, 0x22242b, DT_END_ELLIPSIS);
        }
        RestoreDC(dc, old);
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dark_menu_rows_and_shortcuts() {
        unsafe {
            prefs::toggle(Theme);
            let mut menu = Menu::default();
            menu.add(1, "Open repository\tCtrl+G", 0);
            menu.add(0, "", MF_SEPARATOR);
            menu.add(2, "Close all tabs", MF_GRAYED);
            let face = font("Segoe UI", 14, false);
            CURRENT.replace(Some(Style {
                rows: menu.rows,
                dpi: 96,
                face,
                width: 295,
            }));
            let screen = GetDC(null_mut());
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, 310, 40);
            let old = SelectObject(dc, bitmap);
            for (data, height) in [(1, 27), (2, 9), (3, 27)] {
                let mut m = MEASUREITEMSTRUCT {
                    CtlType: ODT_MENU,
                    itemData: data,
                    ..Default::default()
                };
                assert!(paint(
                    WM_MEASUREITEM,
                    (&mut m as *mut MEASUREITEMSTRUCT) as isize
                ));
                assert_eq!((m.itemWidth, m.itemHeight), (295, height));
                let d = DRAWITEMSTRUCT {
                    CtlType: ODT_MENU,
                    hDC: dc,
                    itemData: data,
                    itemState: ODS_SELECTED,
                    rcItem: RECT {
                        right: 295,
                        bottom: height as i32,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                assert!(paint(WM_DRAWITEM, (&d as *const DRAWITEMSTRUCT) as isize));
                assert_eq!(
                    GetPixel(dc, 1, 1),
                    rgb(if data == 1 { 0xe0ecff } else { 0xf7f8fa })
                );
            }
            CURRENT.take();
            prefs::toggle(Theme);
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen);
            DeleteObject(face);
        }
    }
}
