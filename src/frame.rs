//! Extend the toolbar to the top of the window while keeping the system frame
//! on the other sides. Windows still handles sizing, moving and the system menu.
use super::*;

pub const BUTTON_WIDTH: i32 = 46;
pub const CONTROLS: i32 = BUTTON_WIDTH * 3;

pub unsafe fn client_area(h: HWND, w: usize, l: isize) -> isize {
    // In both WM_NCCALCSIZE forms the proposed window RECT is first.
    let rect = l as *mut RECT;
    let outer = *rect;
    DefWindowProcW(h, WM_NCCALCSIZE, w, l);
    // Maximized windows extend beyond the screen by the resize border.
    // Use the border chosen by Windows for this particular DPI and monitor.
    let inset = if IsZoomed(h) != 0 {
        (outer.bottom - (*rect).bottom).max(0)
    } else {
        0
    };
    (*rect).top = outer.top + inset;
    0
}

fn region(p: POINT, r: RECT, dpi: i32, zoomed: bool, action: Act) -> u32 {
    if !zoomed {
        let grip = (5 * dpi + 48) / 96;
        let corner = (9 * dpi + 48) / 96;
        let left = p.x < 0;
        let right = p.x >= r.right;
        if p.y < grip || ((left || right) && p.y < corner) {
            return if p.x < corner {
                HTTOPLEFT
            } else if p.x >= r.right - corner {
                HTTOPRIGHT
            } else {
                HTTOP
            };
        }
        if p.y >= r.bottom || ((left || right) && p.y >= r.bottom - corner) {
            return if p.x < corner {
                HTBOTTOMLEFT
            } else if p.x >= r.right - corner {
                HTBOTTOMRIGHT
            } else {
                HTBOTTOM
            };
        }
        if left {
            return HTLEFT;
        }
        if right {
            return HTRIGHT;
        }
    }
    if p.y >= 0 && p.y < TOOLS * dpi / 96 && p.x >= 0 && p.x < r.right {
        return match action {
            Nothing => HTCAPTION,
            WinMax => HTMAXBUTTON,
            _ => HTCLIENT,
        };
    }
    HTCLIENT
}
unsafe fn point(h: HWND, l: isize) -> POINT {
    let mut p = POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    };
    ScreenToClient(h, &mut p);
    p
}
pub unsafe fn hit(h: HWND, l: isize) -> isize {
    let p = point(h, l);
    let dpi = GetDpiForWindow(h).max(1) as i32;
    let mut bounds = RECT::default();
    GetClientRect(h, &mut bounds);
    let action = if p.y >= 0 && p.y < TOOLS * dpi / 96 {
        APP.with(|cell| {
            cell.try_borrow().ok().and_then(|a| {
                a.as_ref()
                    .map(|app| app.hit(p.x * 96 / dpi, p.y * 96 / dpi))
            })
        })
        .unwrap_or(BlockDrag)
    } else {
        Nothing
    };
    region(p, bounds, dpi, IsZoomed(h) != 0, action) as isize
}

pub unsafe fn command(h: HWND, a: Act) {
    let cmd = match a {
        WinMin => SC_MINIMIZE,
        WinMax if IsZoomed(h) != 0 => SC_RESTORE,
        WinMax => SC_MAXIMIZE,
        WinClose => SC_CLOSE,
        _ => return,
    };
    // Defer until the application borrow is released. In particular SC_CLOSE
    // must go through WM_CLOSE and the existing unsaved-preview confirmation.
    PostMessageW(h, WM_SYSCOMMAND, cmd as usize, 0);
}

// Return HTMAXBUTTON for the native maximize hover target. Route its press
// through the same capture/cancel path as the adjacent client buttons.
pub unsafe fn max_mouse(h: HWND, m: u32, l: isize) -> isize {
    let p = point(h, l);
    let coord = (((p.y as u16 as u32) << 16) | p.x as u16 as u32) as isize;
    let msg = if m == WM_NCLBUTTONUP {
        WM_LBUTTONUP
    } else {
        WM_LBUTTONDOWN
    };
    SendMessageW(h, msg, 0, coord)
}
pub unsafe fn hover(h: HWND, over: bool) {
    APP.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut()
            && let Some(app) = state.as_mut()
        {
            if over {
                if app.hover != WinMax {
                    TrackMouseEvent(&mut TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_NONCLIENT | TME_LEAVE,
                        hwndTrack: h,
                        dwHoverTime: 0,
                    });
                    app.hover = WinMax;
                    InvalidateRect(h, null(), 0);
                }
            } else if app.hover == WinMax {
                app.hover = Nothing;
                InvalidateRect(h, null(), 0);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_and_move_regions() {
        for dpi in [96, 120, 144, 192] {
            let px = |v: i32| v * dpi / 96;
            let r = RECT {
                right: px(984),
                bottom: px(600),
                ..Default::default()
            };
            let part = |x, y, zoom, a| region(POINT { x: px(x), y: px(y) }, r, dpi, zoom, a);
            for (x, y, want) in [
                (-3, 2, HTTOPLEFT),
                (320, 2, HTTOP),
                (986, 2, HTTOPRIGHT),
                (-3, 100, HTLEFT),
                (986, 100, HTRIGHT),
                (-3, 602, HTBOTTOMLEFT),
                (340, 602, HTBOTTOM),
                (986, 602, HTBOTTOMRIGHT),
            ] {
                assert_eq!(part(x, y, false, Nothing), want);
            }
            assert_eq!(part(420, 22, false, Nothing), HTCAPTION);
            assert_eq!(part(420, 43, false, Nothing), HTCLIENT);
            assert_eq!(part(420, 1, true, Nothing), HTCAPTION);
            assert_eq!(part(914, 22, true, WinMax), HTMAXBUTTON);
            for a in [Find, Repo, Open, Theme, BlockDrag, WinMin, WinClose] {
                assert_eq!(part(40, 22, false, a), HTCLIENT);
            }
        }
    }

    #[test]
    fn native_frame_and_commands() {
        unsafe {
            let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let class = wide("LineDiffFrameTest");
            let instance = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&wc), 0);
            APP.with(|c| c.replace(Some(App::new(Session::fixture()))));
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                wide("test").as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                -3200,
                -1100,
                1200,
                700,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!h.is_null());
            let reframe = || {
                SetWindowPos(
                    h,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
                let mut outer = RECT::default();
                let mut inner = RECT::default();
                let mut pt = POINT::default();
                GetWindowRect(h, &mut outer);
                GetClientRect(h, &mut inner);
                ClientToScreen(h, &mut pt);
                let dc = GetDC(h);
                SendMessageW(h, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
                ReleaseDC(h, dc);
                (outer, inner, pt)
            };
            let (outer, inner, origin) = reframe();
            assert_eq!(origin.y, outer.top, "native caption still takes up space");
            let dpi = GetDpiForWindow(h) as i32;
            let width = inner.right * 96 / dpi;
            let coord = |x: i32, y: i32| ((x as u16 as u32) | ((y as u16 as u32) << 16)) as isize;
            let pos = |x: i32, y: i32| coord(origin.x + x * dpi / 96, origin.y + y * dpi / 96);
            let hit = |x, y| SendMessageW(h, WM_NCHITTEST, 0, pos(x, y)) as u32;
            assert_eq!(hit(270, 0), HTTOP);
            assert_eq!(hit(21, 21), HTCLIENT);
            let drag = APP.with_borrow(|state| {
                (30..width - CONTROLS - 20)
                    .find(|&x| {
                        (x - 16..=x + 16).all(|p| state.as_ref().unwrap().hit(p, 21) == Nothing)
                    })
                    .unwrap()
            });
            assert_eq!(hit(drag, 21), HTCAPTION);
            let take = || {
                let mut m = MSG::default();
                assert_ne!(
                    PeekMessageW(&mut m, h, WM_SYSCOMMAND, WM_SYSCOMMAND, PM_REMOVE),
                    0
                );
                m
            };
            SendMessageW(h, WM_NCLBUTTONDBLCLK, HTCAPTION as usize, pos(drag, 21));
            assert_eq!(take().wParam, SC_MAXIMIZE as usize);
            let mx = width - BUTTON_WIDTH * 3 / 2;
            assert_eq!(hit(mx, 21), HTMAXBUTTON);
            SendMessageW(h, WM_NCLBUTTONDOWN, HTMAXBUTTON as usize, pos(mx, 21));
            SendMessageW(h, WM_NCLBUTTONUP, HTMAXBUTTON as usize, pos(mx, 21));
            assert_eq!(take().wParam, SC_MAXIMIZE as usize);
            // Exercise the maximized non-client layout without showing a window.
            let normal = GetWindowLongPtrW(h, GWL_STYLE);
            SetWindowLongPtrW(h, GWL_STYLE, normal | WS_MAXIMIZE as isize);
            let (outer, inner, origin) = reframe();
            assert!(IsZoomed(h) != 0);
            assert_eq!(origin.y - outer.top, outer.bottom - inner.bottom - origin.y);
            assert!(origin.y > outer.top);
            command(h, WinMax);
            assert_eq!(take().wParam, SC_RESTORE as usize);
            SetWindowLongPtrW(h, GWL_STYLE, normal);
            reframe();
            let send = |msg, x| SendMessageW(h, msg, 0, coord(x * dpi / 96, 21 * dpi / 96));
            let min = width - BUTTON_WIDTH * 5 / 2;
            let close = width - BUTTON_WIDTH / 2;
            send(WM_LBUTTONDOWN, min);
            send(WM_LBUTTONUP, min);
            assert_eq!(take().wParam, SC_MINIMIZE as usize);
            send(WM_LBUTTONDOWN, close);
            send(WM_LBUTTONUP, min);
            let mut pending = MSG::default();
            assert_eq!(
                PeekMessageW(&mut pending, h, WM_SYSCOMMAND, WM_SYSCOMMAND, PM_NOREMOVE),
                0
            );
            APP.with_borrow_mut(|app| app.as_mut().unwrap().action(h, Apply(0, 1)));
            reframe();
            send(WM_LBUTTONDOWN, close);
            send(WM_LBUTTONUP, close);
            let close_request = take();
            assert_eq!(close_request.wParam, SC_CLOSE as usize);
            assert!(APP.with_borrow(|state| state.as_ref().unwrap().tab_dirty(0)));
            // Undo before dispatching so the test never opens a destructive confirmation dialog.
            APP.with_borrow_mut(|app| app.as_mut().unwrap().action(h, Undo));
            DispatchMessageW(&close_request);
            assert_eq!(IsWindow(h), 0);
            APP.with(|c| c.take());
            UnregisterClassW(class.as_ptr(), instance);
            SetThreadDpiAwarenessContext(previous);
        }
    }
}
