//! UI and model regression tests. The default suite runs on synthetic
//! fixtures. Optional Git integration tests expect prepared local repositories.
use super::*;
#[test]
fn render_and_interact() {
    unsafe {
        let old_awareness = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
        let (w, h) = if std::env::var_os("LINEDIFF_WIDE").is_some() {
            (1324, 790)
        } else {
            (984, 660)
        };
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            wide("STATIC").as_ptr(),
            wide("Test").as_ptr(),
            WS_POPUP,
            GetSystemMetrics(SM_XVIRTUALSCREEN) - w - 128,
            0,
            w,
            h,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!hwnd.is_null());
        let dc = GetDC(hwnd);
        let mem = CreateCompatibleDC(dc);
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as _,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut ptr = null_mut();
        let bm = CreateDIBSection(dc, &bi, 0, &mut ptr, null_mut(), 0);
        let old = SelectObject(mem, bm);
        let render = |a: &mut App, name: &str| {
            a.draw(hwnd, mem);
            check_chrome(a, w);
            if a.search.visible() {
                let dpi = GetDpiForWindow(hwnd) as i32;
                let saved = SaveDC(mem);
                SetViewportOrgEx(mem, (41 * dpi + 48) / 96, (12 * dpi + 48) / 96, null_mut());
                SendMessageW(
                    a.search.field,
                    WM_PRINTCLIENT,
                    mem as usize,
                    (PRF_CLIENT | PRF_ERASEBKGND) as isize,
                );
                RestoreDC(mem, saved);
            }
            GdiFlush();
            if let Some(out) = std::env::var_os("LINEDIFF_CHECK_DIR") {
                let data = std::slice::from_raw_parts(ptr as *const u8, (w * h * 4) as usize);
                std::fs::write(PathBuf::from(out).join(format!("{name}.bgra")), data).unwrap()
            }
        };
        let mut home = App::new(Session::new(&[]).unwrap());
        render(&mut home, "welcome");
        for action in [
            NextFile, PrevFile, Refresh, Find, CloseTabs, Next, Prev, Fold,
        ] {
            home.action(hwnd, action);
            assert!(home.tabs.is_empty() && home.loader.pending.is_none());
            assert!(home.doc.data.iter().all(String::is_empty));
        }
        home.draw(hwnd, mem);
        assert!(home.tabs.is_empty() && home.session.files.is_empty());
        assert_eq!(home.current_tab, None);
        assert_eq!(home.title(), "LineDiff");
        assert!(home.hits.iter().all(|(_, a)| matches!(
            a,
            Repo | Open | Theme | Language | Help | WinMin | WinMax | WinClose
        )));
        for (a, name) in [(Language, "home-en"), (Theme, "home-dark")] {
            let r = home.hits.iter().find(|p| p.1 == a).unwrap().0;
            for event in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                home.event(hwnd, event, 0, ((r.top + 10) * 65536 + r.left + 8) as isize);
            }
            render(&mut home, name);
        }
        assert!(english() && dark());
        assert_eq!(tr("工作区", "Working tree"), "Working tree");
        assert_eq!(prefs::notice("文件超过 6 MiB"), "File exceeds 6 MiB.");
        assert_eq!(prefs::notice("用户代码"), "用户代码");
        assert_eq!(prefs::color(WHITE), 0x1e1f22);
        home.action(hwnd, Language);
        render(&mut home, "home-zh-dark");
        home.action(hwnd, Theme);
        assert!(!english() && !dark());
        let alternate = |a: &mut App, name: &str| {
            let state = (
                a.tabs.len(),
                a.current_tab,
                a.scroll,
                a.dirty,
                a.history.len(),
                a.doc.stats,
            );
            a.action(hwnd, Theme);
            a.action(hwnd, Language);
            render(a, name);
            assert_eq!(
                state,
                (
                    a.tabs.len(),
                    a.current_tab,
                    a.scroll,
                    a.dirty,
                    a.history.len(),
                    a.doc.stats
                )
            );
            a.action(hwnd, Language);
            a.action(hwnd, Theme);
            a.draw(hwnd, mem);
        };
        let mut a = App::new(Session::fixture());
        let check_narrow = |app: &mut App, name: &str| {
            for width in [784, 857, 912, 957, 958, 1017, 1018, 1120, 1217, 1218, 1440] {
                let height = 450;
                app.draw_scaled(
                    mem,
                    RECT {
                        right: width.min(w),
                        bottom: height,
                        ..Default::default()
                    },
                    96,
                );
                check_chrome(app, width.min(w));
                if width == 784
                    && let Some(path) = std::env::var_os("LINEDIFF_CHECK_DIR")
                {
                    GdiFlush();
                    let data = std::slice::from_raw_parts(ptr as *const u8, (w * h * 4) as usize);
                    std::fs::write(PathBuf::from(path).join(format!("{name}.bgra")), data).unwrap();
                }
            }
        };
        check_narrow(&mut a, "narrow-pair");
        render(&mut a, "rust");
        alternate(&mut a, "rust-dark");
        assert_eq!(
            a.doc.stats,
            Stats {
                added: 8,
                removed: 4
            }
        );
        let dpi = GetDpiForWindow(hwnd) as i32;
        let click = |r: RECT, dx: i32| {
            (((r.top + 5) * dpi / 96) * 65536 + (r.left * dpi + 48) / 96 + dx) as isize
        };
        let t = a.hits.iter().find(|p| p.1 == Text(1, 4)).unwrap().0;
        let p = click(t, a.cell * 9);
        a.event(hwnd, WM_LBUTTONDBLCLK, 0, p);
        assert_eq!(a.selection.unwrap().text(&a.doc, false), "ALARM_TEMP");
        if dpi == 96 {
            assert!(a.rails[0].range < a.rails[1].range);
        }
        a.action(hwnd, Find);
        assert!(a.search.visible());
        assert_eq!(a.search.query, "ALARM_TEMP");
        assert_eq!(a.search.total, 2);
        a.action(hwnd, FindStep(false));
        assert_eq!(a.selection.unwrap().anchor.line, 15);
        if std::env::var_os("LINEDIFF_CHECK_DIR").is_some() {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            render(&mut a, "search");
            ShowWindow(hwnd, SW_HIDE);
        }
        a.action(hwnd, FindStep(false));
        assert_eq!(a.selection.unwrap().anchor.line, 4);
        a.action(hwnd, FindSide);
        assert_eq!(a.selection.unwrap().side, 0);
        a.action(hwnd, FindStep(true));
        assert_eq!(a.search.current, 1);
        SetWindowTextW(a.search.field, wide("NoSuchToken").as_ptr());
        a.update_find(hwnd);
        assert!(a.selection.is_none());
        assert_eq!(a.search.total, 0);
        a.action(hwnd, FindClose);
        assert!(!a.search.visible());
        render(&mut a, "closed");
        a.event(hwnd, WM_LBUTTONDOWN, 0, click(t, a.cell * 18));
        a.event(hwnd, WM_MOUSEMOVE, 0, click(t, a.cell * 8));
        a.event(hwnd, WM_LBUTTONUP, 0, click(t, a.cell * 8));
        assert_eq!(a.selection.unwrap().text(&a.doc, false), "ALARM_TEMP");
        let line = a.hits.iter().find(|p| p.1 == Line(1, 4)).unwrap().0;
        a.event(hwnd, WM_LBUTTONDOWN, 0, click(line, 4));
        a.event(hwnd, WM_LBUTTONUP, 0, click(line, 4));
        assert_eq!(
            a.selection.unwrap().text(&a.doc, false),
            "#define ALARM_TEMP 85"
        );
        let bar = a.hits.iter().find(|p| p.1 == Stripe(1)).unwrap().0;
        let jump = (bar.top..bar.bottom)
            .map(|y| a.hit(bar.left + 1, y))
            .find(|&a| a == Jump(3))
            .unwrap();
        a.action(hwnd, jump);
        assert_eq!(a.active, Some(3));
        a.action(hwnd, Next);
        assert_eq!(a.active, Some(0));
        a.action(hwnd, Unified);
        render(&mut a, "unified");
        assert!(a.unified);
        a.action(hwnd, Split);
        render(&mut a, "split");
        let r = a.hits.iter().find(|p| p.1 == Apply(0, 1)).unwrap().0;
        a.event(
            hwnd,
            WM_LBUTTONDOWN,
            0,
            (((r.top + 4) * GetDpiForWindow(hwnd) as i32 / 96) * 65536
                + (r.left + 5) * GetDpiForWindow(hwnd) as i32 / 96) as isize,
        );
        assert_eq!(a.doc.blocks.len(), 4);
        a.event(hwnd, WM_LBUTTONUP, 0, 0);
        assert_eq!(a.doc.blocks.len(), 4);
        for event in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            a.event(hwnd, event, 0, click(r, 5));
        }
        assert_eq!(a.doc.blocks.len(), 3);
        assert_eq!(
            a.doc.stats,
            Stats {
                added: 5,
                removed: 2
            }
        );
        a.action(hwnd, Undo);
        assert!(!a.dirty.contains(&true));
        assert_eq!(a.doc.blocks.len(), 4);
        render(&mut a, "restored");
        for k in 0..2 {
            a.drag = VScroll(k);
            a.drag_origin = (0, 0);
            a.scroll_to(0, 5000);
            assert_eq!(a.scroll, a.max);
            a.draw(hwnd, mem);
            a.scroll_to(0, 0);
            assert_eq!(a.scroll, 0);
            a.draw(hwnd, mem);
        }
        a.drag = Nothing;
        let long = (0..80)
            .map(|i| format!("温度 = {i};\n"))
            .collect::<String>();
        a.doc.data = [long.clone(), long];
        a.doc.build(true);
        a.fold = true;
        a.clear();
        a.draw(hwnd, mem);
        a.action(hwnd, Find);
        SetWindowTextW(a.search.field, wide("温度 = 64").as_ptr());
        a.update_find(hwnd);
        assert!(!a.fold);
        assert_eq!(a.search.total, 1);
        assert_eq!(a.selection.unwrap().text(&a.doc, false), "温度 = 64");
        assert!(a.dest > a.lh() * 30);
        a.action(hwnd, FindClose);
        let mut b = App::new(
            Session::new(&[
                PathBuf::from("fixtures/before.c"),
                PathBuf::from("fixtures/after.c"),
            ])
            .unwrap(),
        );
        render(&mut b, "files");
        let pair = b.session.paths();
        b.open(hwnd, &pair);
        wait(&mut b, hwnd);
        assert_eq!(b.tabs.len(), 1);
        b.open(hwnd, &[pair[1].clone(), pair[0].clone()]);
        wait(&mut b, hwnd);
        assert_eq!(b.tabs.len(), 2);
        b.action(hwnd, CloseTab(1));
        assert_eq!(b.session.paths(), pair);
        b.action(hwnd, CloseTab(0));
        assert!(b.current_tab.is_none());
        assert_eq!(b.title(), "LineDiff");
        render(&mut b, "empty");
        assert_eq!(b.recents.count(1), 2);
        let item = b
            .recents
            .items
            .iter()
            .position(|r| {
                r.same(&Recent::Pair(
                    std::path::absolute(&pair[0]).unwrap(),
                    std::path::absolute(&pair[1]).unwrap(),
                ))
            })
            .unwrap();
        let tap = |app: &mut App, act: Act| {
            let rect = app
                .hits
                .iter()
                .find(|p| p.1 == act)
                .unwrap_or_else(|| panic!("missing action {act:?}"))
                .0;
            for m in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                app.event(hwnd, m, 0, click(rect, 8));
            }
        };
        tap(&mut b, Reopen(item));
        wait(&mut b, hwnd);
        assert_eq!(b.doc.data[0], std::fs::read_to_string(&pair[0]).unwrap());
        assert_eq!(b.doc.data[1], std::fs::read_to_string(&pair[1]).unwrap());
        assert_eq!(b.tabs.len(), 1);
        b.action(hwnd, Apply(0, 1));
        let preview = b.doc.data[1].clone();
        b.draw(hwnd, mem);
        tap(&mut b, StartPage);
        render(&mut b, "recent-overlay");
        assert!(b.at_home() && b.recents.overlay);
        tap(&mut b, Reopen(0));
        assert!(!b.at_home());
        assert_eq!(b.tabs.len(), 1);
        assert!(b.dirty[1] && !b.history.is_empty());
        assert_eq!(b.doc.data[1], preview);
        b.action(hwnd, Undo);
        b.action(hwnd, CloseTabs);
        render(&mut b, "recent-local");
        tap(&mut b, Forget(1));
        b.draw(hwnd, mem);
        assert!(b.at_home() && b.recents.items.len() == 1);
        tap(&mut b, Forget(0));
        render(&mut b, "recent-empty");
        assert!(b.recents.items.is_empty());
        assert!(pair.iter().all(|p| p.is_file()));
        assert!(
            !b.hits
                .iter()
                .any(|(_, a)| matches!(a, ClearRecent | Forget(_) | Reopen(_)))
        );
        assert!(matches!(b.session.source, Source::Empty));
        assert!(b.hits.iter().any(|p| p.1 == Language));
        assert!(b.hits.iter().any(|p| p.1 == Theme));
        // Simulate a full tab strip without touching user files.
        for i in 0..15 {
            let pair = [
                PathBuf::from(format!("old{i}/common.rs")),
                PathBuf::from(format!("src{i}/common.rs")),
            ];
            let session = Arc::new(Session::new(&pair).unwrap());
            let doc = Doc::load(&a.session, 0, false);
            b.accept_loaded(
                hwnd,
                jobs::Loaded {
                    session,
                    doc,
                    file: Some(0),
                },
                false,
                false,
            );
        }
        b.draw(hwnd, mem);
        assert!(b.tab_first > 0 && b.hits.iter().any(|(_, a)| *a == TabList));
        assert!(b.hits.iter().any(|(_, a)| *a == CloseTab(14)));
        assert_ne!(b.tab_labels()[0], b.tab_labels()[1]);
        b.action(hwnd, CycleTab(false));
        b.draw(hwnd, mem);
        assert_eq!(b.tab_first, 0);
        assert_eq!(b.current_tab, Some(0));
        b.action(hwnd, CycleTab(true));
        assert_eq!(b.current_tab, Some(14));
        b.action(hwnd, CloseTabs);
        b.open(hwnd, &pair);
        wait(&mut b, hwnd);
        assert_eq!(b.tabs.len(), 1);
        render(&mut b, "reopen");
        // Cached and full paints must be identical, including hit testing.
        b.scroll = 57;
        b.draw(hwnd, mem);
        GdiFlush();
        let snapshot =
            || std::slice::from_raw_parts(ptr as *const u8, (w * h * 4) as usize).to_vec();
        let cached = snapshot();
        let hits = b.hits.iter().map(|p| p.1).collect::<Vec<_>>();
        b.surfaces = None;
        b.draw(hwnd, mem);
        GdiFlush();
        assert!(cached == snapshot());
        assert_eq!(hits, b.hits.iter().map(|p| p.1).collect::<Vec<_>>());
        if std::env::var_os("LINEDIFF_PERF").is_some() {
            let l = (0..10000)
                .map(|i| format!("    int current_{i} = read_temp(frame) + 1;\n"))
                .collect::<String>();
            let r = (0..10000)
                .map(|i| {
                    format!(
                        "    int current_{i} = read_temp(frame) + {};\n",
                        if i % 10 == 0 { 2 } else { 1 }
                    )
                })
                .collect::<String>();
            b.doc.data = [l, r];
            b.doc.build(false);
            let mut ms = Vec::new();
            for j in 0..210 {
                b.epoch = 100;
                b.scroll = (3000 + j) * 24;
                let start = std::time::Instant::now();
                b.draw(hwnd, mem);
                GdiFlush();
                if j >= 10 {
                    ms.push(start.elapsed().as_secs_f64() * 1000.0);
                }
            }
            ms.sort_by(f64::total_cmp);
            println!(
                "render {w}x{h}, {} blocks, n={} p50={:.3} p95={:.3} ms",
                b.doc.blocks.len(),
                ms.len(),
                ms[100],
                ms[190]
            );
        }

        if let Some(dir) = std::env::var_os("LINEDIFF_WORKSPACE_CASES") {
            let dir = PathBuf::from(dir);
            let mut app = App::new(Session::new(&[]).unwrap());
            app.open(hwnd, &[dir.join("clean-project")]);
            wait(&mut app, hwnd);
            assert_workspace(&app);
            assert!(app.tabs.is_empty() && app.session.files.is_empty());
            render(&mut app, "clean");
            assert!(!app.hits.iter().any(|p| matches!(p.1, File(_))));
            app.open(hwnd, &[dir.join("new-project")]);
            wait(&mut app, hwnd);
            assert_workspace(&app);
            let info = app.session.workspace.as_ref().unwrap();
            assert_eq!(
                (info.branch.as_str(), info.added, info.untracked),
                ("main", 1, 2)
            );
            assert_eq!(
                app.session.summary,
                (
                    Stats {
                        added: 3,
                        removed: 0
                    },
                    1
                )
            );
            render(&mut app, "initial");
            app.action(hwnd, File(2));
            wait(&mut app, hwnd);
            assert!(app.doc.data[0].is_empty() && app.doc.data[1].contains("int current"));
            app.action(hwnd, ShowLog);
            app.draw(hwnd, mem);
            assert!(app.show_log() && app.nav.pending().is_none());
            assert!(
                app.hits
                    .iter()
                    .all(|p| !matches!(p.1, Inspect(_) | File(_)))
            );
            tap(&mut app, ShowFiles);
            assert!(app.doc.data[1].contains("int current") && !app.in_overview());
            app.action(hwnd, Overview);
            assert_workspace(&app);
            app.action(hwnd, CloseTabs);
            assert_workspace(&app);
        }
        if let Some(path) = std::env::var_os("LINEDIFF_CHECK_GIT") {
            let s = Session::new(&[path.into()]).unwrap();
            let mut repo = App::new(s);
            render(&mut repo, "git");
            assert_eq!(repo.recents.count(0), 1);
            tap(&mut repo, StartPage);
            render(&mut repo, "recent-projects");
            tap(&mut repo, Reopen(0));
            wait(&mut repo, hwnd);
            assert_workspace(&repo);
            repo.draw(hwnd, mem);
            repo.action(hwnd, Theme);
            render(&mut repo, "workspace-zh-dark");
            repo.action(hwnd, Theme);
            alternate(&mut repo, "git-dark");
            repo.action(hwnd, Language);
            repo.action(hwnd, Theme);
            let narrow = RECT {
                right: 784,
                bottom: 450,
                ..Default::default()
            };
            repo.draw_scaled(mem, narrow, 96);
            GdiFlush();
            if let Some(dir) = std::env::var_os("LINEDIFF_CHECK_DIR") {
                let data = std::slice::from_raw_parts(ptr as *const u8, (w * h * 4) as usize);
                std::fs::write(PathBuf::from(dir).join("narrow.bgra"), data).unwrap();
            }
            repo.action(hwnd, Theme);
            repo.action(hwnd, Language);
            repo.draw(hwnd, mem);
            assert_workspace(&repo);
            assert!(repo.tabs.is_empty());
            assert!(repo.hits.iter().any(|p| p.1 == Overview));
            assert!(
                !repo
                    .hits
                    .iter()
                    .any(|p| matches!(p.1, CopyHash | CopyMessage | Text(..) | Apply(..)))
            );
            repo.action(hwnd, Refresh);
            wait(&mut repo, hwnd);
            assert_workspace(&repo);
            repo.draw(hwnd, mem);
            if repo.session.files.len() == 4
                && repo.session.files.iter().any(|e| e.name == "温度 test.h")
            {
                assert_eq!(
                    repo.session.summary,
                    (
                        Stats {
                            added: 10,
                            removed: 5
                        },
                        0
                    )
                );
            }
            if repo.session.files.len() >= 2 {
                let row = repo
                    .hits
                    .iter()
                    .find(|p| p.1 == File(1) && p.0.left > repo.sidebar)
                    .unwrap()
                    .0;
                for m in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                    repo.event(hwnd, m, 0, click(row, 16));
                }
                wait(&mut repo, hwnd);
                assert_eq!(repo.selected_file(), Some(1));
                assert_eq!(repo.tabs.len(), 1);
                repo.action(hwnd, Overview);
                assert_workspace(&repo);
                repo.action(hwnd, File(1));
                assert_eq!(repo.tabs.len(), 1);
                assert_eq!(repo.selected_file(), Some(1));
                repo.action(hwnd, CloseTab(0));
                assert_workspace(&repo);
                assert!(repo.tabs.is_empty());
            }
            for i in 0..repo.session.files.len() {
                repo.action(hwnd, File(i));
                wait(&mut repo, hwnd);
                assert_eq!(repo.index, i);
                assert!(!repo.doc.blocks.is_empty(), "{}", repo.doc.message);
            }
        }
        if let Some(path) = std::env::var_os("LINEDIFF_HISTORY") {
            let mut r = App::new(Session::new(&[path.into()]).unwrap());
            render(&mut r, "worktree");
            assert_workspace(&r);
            // The worktree tab here must have been explicitly opened.
            let row = r
                .hits
                .iter()
                .find(|p| p.1 == File(0) && p.0.left < r.sidebar)
                .unwrap()
                .0;
            for m in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                r.event(hwnd, m, 0, click(row, 8));
            }
            wait(&mut r, hwnd);
            assert_eq!(r.selected_file(), Some(0));
            // Browse from a working-tree diff without leaving it. A late
            // history response must not take over after switching back.
            let original_worktree = r.doc.data.clone();
            r.draw(hwnd, mem);
            tap(&mut r, ShowLog);
            assert!(r.nav.pending().is_some());
            r.action(hwnd, ShowFiles);
            assert!(!r.show_log() && r.nav.pending().is_none());
            r.action(hwnd, ShowLog);
            wait(&mut r, hwnd);
            render(&mut r, "worktree-log");
            assert!(r.show_log() && r.session.workspace.is_some());
            assert_eq!(r.sidebar_commit(), None);
            assert_eq!(r.log_context().log.len(), 6);
            assert!(r.log_context().chosen.is_none() && r.log_context().files.is_empty());
            tap(&mut r, ShowFiles);
            r.draw(hwnd, mem);
            assert_eq!(r.sidebar_file(), Some(0));
            assert!(r.file_context().workspace.is_some());
            assert_eq!(r.doc.data, original_worktree);
            tap(&mut r, ShowLog);
            assert!(r.nav.pending().is_none());
            r.draw(hwnd, mem);
            tap(&mut r, Inspect(0));
            wait(&mut r, hwnd);
            render(&mut r, "inspect-other");
            assert!(!r.hits.iter().any(|p| p.1 == Pin));
            assert_eq!(r.file_context().chosen, Some(0));
            assert_eq!(r.sidebar_file(), None);
            assert_eq!(r.doc.data, original_worktree);
            assert!(r.nav.files.is_some() && r.session.workspace.is_some());
            tap(&mut r, InspectedDetails);
            assert!(r.in_overview() && r.session.chosen == Some(0));
            assert_eq!(r.tabs.len(), 1);
            r.action(hwnd, SelectTab(0));
            assert_eq!(r.doc.data, original_worktree);
            let log = r.session.history(0, None).unwrap();
            assert_eq!(log.log.len(), 6);
            assert_eq!(log.files.len(), 4);
            assert_eq!(
                log.summary,
                (
                    Stats {
                        added: 16,
                        removed: 6
                    },
                    0
                )
            );
            assert_eq!(
                log.selected().unwrap().subject,
                "调整报警阈值并增加回差判断"
            );
            let src = log.load(0).unwrap().1;
            assert!(src[1].contains("ALARM_TEMP 85"));
            assert!(src[0].contains("ALARM_TEMP 80"));
            assert!(log.load(3).unwrap().1[1].contains("85"));
            let first = log.commit(5).unwrap();
            assert_eq!(&first.load(0).unwrap().1[0], "");
            r.action(hwnd, Commits);
            wait(&mut r, hwnd);
            render(&mut r, "history");
            assert_eq!(r.session.chosen, Some(0));
            assert!(r.in_overview());
            assert_eq!(r.tabs.len(), 1);
            assert_eq!(r.selected_file(), None);
            assert!(r.doc.label[0].is_empty() && r.doc.data.iter().all(String::is_empty));
            assert!(
                r.hits
                    .iter()
                    .all(|p| !matches!(p.1, Text(..) | Line(..) | Apply(..)))
            );
            assert_eq!(r.session.selected().unwrap().email, "demo@example.invalid");
            assert_eq!(
                r.session.selected().unwrap().committed,
                "2026-12-16 09:35:00 +0800"
            );
            // Check wrapped text, an empty commit and a long, scrollable file list.
            let mut detail = (*r.session).clone();
            detail.log[0].message="调整报警阈值并增加回差判断\n\n将报警温度从 80 ℃ 调整到 85 ℃，并在温度回落到 75 ℃ 后解除报警。\n补充边界温度测试，覆盖持续高温和降温后重新触发的情况。".into();
            r.show_overview(hwnd, Arc::new(detail.clone()));
            render(&mut r, "message");
            alternate(&mut r, "message-dark");
            r.action(hwnd, Language);
            check_narrow(&mut r, "narrow-commit");
            r.action(hwnd, Language);
            r.draw(hwnd, mem);
            assert_eq!(r.selected_file(), None);
            detail.log[0].message = "测试提交\n\n".repeat(48).into();
            detail.log[0].parents = format!("{} {}", detail.log[1].id, detail.log[2].id);
            detail.log[0].committer = "Tester".to_owned();
            detail.log[0].authored = "2026-12-15 09:35:00 +0800".to_owned();
            r.show_overview(hwnd, Arc::new(detail.clone()));
            r.draw(hwnd, mem);
            assert!(r.max > 0 && r.hits.iter().any(|p| p.1 == VScroll(1)));
            assert!(
                !r.hits
                    .iter()
                    .any(|p| p.1 == File(0) && p.0.left > r.sidebar)
            );
            r.scroll = r.max;
            r.draw(hwnd, mem);
            assert!(
                r.hits
                    .iter()
                    .any(|p| p.1 == File(3) && p.0.left > r.sidebar)
            );
            detail.files.clear();
            detail.summary = Default::default();
            detail.log[0].message = "空提交".into();
            r.show_overview(hwnd, Arc::new(detail));
            r.draw(hwnd, mem);
            assert!(r.in_overview());
            assert!(!r.hits.iter().any(|p| matches!(p.1, File(..))));
            r.action(hwnd, Commit(5));
            wait(&mut r, hwnd);
            assert!(r.in_overview() && r.session.selected().unwrap().parents.is_empty());
            r.action(hwnd, Commit(0));
            wait(&mut r, hwnd);
            r.action(hwnd, Refresh);
            wait(&mut r, hwnd);
            assert!(r.in_overview() && r.tabs.len() == 1);
            r.draw(hwnd, mem);
            let file = r
                .hits
                .iter()
                .find(|p| p.1 == File(0) && p.0.left > r.sidebar)
                .unwrap()
                .0;
            for m in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                r.event(hwnd, m, 0, click(file, 12));
            }
            wait(&mut r, hwnd);
            assert!(r.doc.data[1].contains("ALARM_TEMP 85"));
            r.action(hwnd, CloseTab(1));
            assert!(r.in_overview() && r.tabs.len() == 1);
            r.action(hwnd, File(0));
            wait(&mut r, hwnd);
            let hist = r.current_tab.unwrap();
            assert_eq!(hist, 1);
            let work_text = r.tabs[0].detail.clone();
            assert_ne!(work_text, r.tabs[hist].detail);
            for i in 1..4 {
                r.action(hwnd, File(i));
                wait(&mut r, hwnd);
            }
            assert_eq!(r.tabs.len(), 5);
            r.action(hwnd, File(0));
            assert_eq!(r.current_tab, Some(hist));
            assert!(r.loader.pending.is_none());
            render(&mut r, "tabs");
            alternate(&mut r, "tabs-dark");
            check_narrow(&mut r, "narrow-diff");
            r.action(hwnd, Theme);
            render(&mut r, "tabs-zh-dark");
            r.action(hwnd, Theme);
            r.action(hwnd, Language);
            render(&mut r, "tabs-en");
            r.action(hwnd, Language);
            r.draw(hwnd, mem);
            // Returning to a tab reuses the document and its preview, even
            // when a newer navigation request was started in the meantime.
            let original = r.doc.data[1].clone();
            r.action(hwnd, Apply(0, 1));
            let preview = r.doc.data[1].clone();
            assert_ne!(original, preview);
            alternate(&mut r, "preview-dark");
            assert_eq!(r.doc.data[1], preview);
            assert!(r.tab_dirty(hist));
            // A pending preview and search must survive both sidebar lists.
            r.draw(hwnd, mem);
            tap(&mut r, ShowLog);
            render(&mut r, "tabs-log");
            assert!(r.show_log() && r.git_diff());
            assert_eq!(r.sidebar_commit(), Some(0));
            assert!(r.hits.iter().any(|p| p.1 == Text(1, 0)));
            tap(&mut r, Inspect(0));
            r.draw(hwnd, mem);
            assert!(!r.show_log() && !r.in_overview());
            assert_eq!(r.current_tab, Some(hist));
            r.action(hwnd, Find);
            SetWindowTextW(r.search.field, wide("ALARM_TEMP").as_ptr());
            r.update_find(hwnd);
            let before = (
                r.search.current,
                r.search.total,
                r.selection,
                r.scroll,
                r.horiz,
            );
            let nav_before = r.recents.items.len();
            r.draw(hwnd, mem);
            tap(&mut r, ShowLog);
            r.draw(hwnd, mem);
            tap(&mut r, Inspect(1));
            wait(&mut r, hwnd);
            r.draw(hwnd, mem);
            assert!(r.search.visible() && r.search.total > 0);
            assert_eq!(
                before,
                (
                    r.search.current,
                    r.search.total,
                    r.selection,
                    r.scroll,
                    r.horiz
                )
            );
            assert_eq!(r.recents.items.len(), nav_before);
            assert_eq!(r.session.chosen, Some(0));
            assert_eq!(r.file_context().chosen, Some(1));
            assert_eq!(r.sidebar_file(), None);
            assert_eq!(r.doc.data[1], preview);
            assert_eq!(r.current_tab, Some(hist));
            assert!(r.tab_dirty(hist));
            r.action(hwnd, FindClose);
            r.draw(hwnd, mem);
            tap(&mut r, ShowLog);
            r.draw(hwnd, mem);
            tap(&mut r, Inspect(0));
            r.draw(hwnd, mem);
            assert_eq!(r.sidebar_file(), Some(0));
            assert_eq!(r.tabs.len(), 5);
            r.action(hwnd, Overview);
            assert!(r.in_overview() && r.tabs.len() == 5 && r.tab_dirty(hist));
            r.action(hwnd, File(0));
            assert_eq!(r.doc.data[1], preview);
            r.action(hwnd, Commit(0));
            assert!(r.in_overview() && r.loader.pending.is_none());
            r.action(hwnd, File(0));
            r.action(hwnd, Unified);
            r.action(hwnd, Fold);
            r.action(hwnd, Zoom(2));
            r.scroll = 48;
            r.horiz = 2;
            r.select_all();
            let selection = r.selection;
            r.action(hwnd, SelectTab(0));
            assert_eq!(r.session.chosen, None);
            assert!(!r.dirty.contains(&true));
            assert!(r.tab_dirty(hist));
            assert!(r.history.is_empty());
            assert!(r.doc.data[1].contains("ALARM_TEMP 95"));
            r.action(hwnd, CycleTab(false));
            assert_eq!(r.current_tab, Some(hist));
            assert_eq!(r.selection, selection);
            assert!(r.unified && r.fold);
            assert_eq!((r.scroll, r.horiz, r.zoom), (48, 2, 2));
            assert_eq!(r.doc.data[1], preview);
            r.action(hwnd, Undo);
            assert_eq!(r.doc.data[1], original);
            assert!(!r.tab_dirty(hist));
            r.action(hwnd, Split);
            r.action(hwnd, Fold);
            r.action(hwnd, ResetZoom);
            // Close a tab on the left with the middle button, then an
            // inactive tab on the right by clicking its close control.
            r.draw(hwnd, mem);
            let pos = r.hits.iter().find(|p| p.1 == SelectTab(0)).unwrap().0;
            r.event(hwnd, WM_MBUTTONUP, 0, click(pos, 15));
            assert_eq!(r.current_tab, Some(0));
            assert_eq!(r.tabs.len(), 4);
            assert_eq!(r.doc.data[1], original);
            r.draw(hwnd, mem);
            let close = r.hits.iter().find(|p| p.1 == CloseTab(1)).unwrap().0;
            for m in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                r.event(hwnd, m, 0, click(close, 8));
            }
            assert_eq!(r.tabs.len(), 3);
            assert_eq!(r.index, 0);
            r.action(hwnd, CloseOthers(1));
            assert_eq!(r.tabs.len(), 1);
            assert_eq!(r.index, 2);
            r.action(hwnd, CloseTabs);
            assert!(r.tabs.is_empty() && r.current_tab.is_none());
            assert_eq!(r.session.chosen, Some(0));
            render(&mut r, "emptyrepo");
            r.action(hwnd, File(0));
            r.action(hwnd, File(1));
            r.action(hwnd, File(2));
            wait(&mut r, hwnd);
            assert_eq!(r.tabs.len(), 3);
            assert_eq!(r.index, 2);
            r.action(hwnd, SelectTab(0));
            wait(&mut r, hwnd);
            assert_eq!(r.doc.data[1], original);
            r.action(hwnd, File(3));
            r.action(hwnd, CloseTab(3));
            wait(&mut r, hwnd);
            assert_eq!(r.index, 2);
            r.action(hwnd, File(0));
            r.action(hwnd, CloseOthers(0));
            assert_eq!(r.tabs.len(), 1);
            r.action(hwnd, NextCommit);
            r.action(hwnd, NextCommit);
            r.action(hwnd, NextCommit);
            wait(&mut r, hwnd);
            assert_eq!(r.session.chosen, Some(3));
            assert!(r.in_overview() && r.tabs.len() == 1);
            r.action(hwnd, Pin);
            wait(&mut r, hwnd);
            assert_eq!(r.session.base.as_ref(), Some(&r.session.log[3].id));
            r.action(hwnd, Commit(0));
            wait(&mut r, hwnd);
            assert!(r.in_overview() && r.tabs.len() == 1);
            render(&mut r, "range");
            r.action(hwnd, File(0));
            wait(&mut r, hwnd);
            assert_eq!(r.doc.data[0].trim_end(), "int temp;");
            assert!(r.doc.data[1].contains("ALARM_TEMP 85"));
            r.action(hwnd, Refresh);
            wait(&mut r, hwnd);
            assert_eq!(r.doc.data[0].trim_end(), "int temp;");
            render(&mut r, "pin");
            let last = r.recents.items[0].clone();
            let mut launch = App::new(Session::new(&[]).unwrap());
            launch.recents.items = r.recents.items.clone();
            launch.draw(hwnd, mem);
            tap(&mut launch, Reopen(0));
            wait(&mut launch, hwnd);
            assert_eq!(launch.session.base, r.session.base);
            assert_eq!(launch.doc.data, r.doc.data);
            assert_eq!(launch.tabs.len(), 1);
            assert!(last.same(&launch.recents.items[0]));
            launch.action(hwnd, StartPage);
            render(&mut launch, "recent-more");
            if launch.recents.count(1) > launch.recents.visible {
                tap(&mut launch, RecentPage(1, false));
                launch.draw(hwnd, mem);
                assert!(launch.recents.offset[1] > 0);
                tap(&mut launch, RecentPage(1, true));
                assert_eq!(launch.recents.offset[1], 0);
            }
            let work_file = launch
                .recents
                .items
                .iter()
                .position(|i| matches!(i, Recent::Git { rev: None, .. }))
                .unwrap();
            launch.action(hwnd, Reopen(work_file));
            wait(&mut launch, hwnd);
            assert!(launch.session.workspace.is_some());
            assert!(launch.doc.data[1].contains("ALARM_TEMP 95"));
            launch.action(hwnd, StartPage);
            launch.event(hwnd, WM_KEYDOWN, VK_ESCAPE as usize, 0);
            assert!(!launch.at_home());
            launch.action(hwnd, CloseTabs);
            let mut screen = App::new(Session::new(&[]).unwrap());
            for p in ["git-sample", "history-sample", "paging-sample"] {
                screen
                    .recents
                    .add(Recent::Project(PathBuf::from("D:\\Projects").join(p)));
            }
            // Use isolated sample records for the manual preview images.
            for want in [2, 1, 0] {
                if let Some(item) = launch.recents.items.iter().find(|r| match r {
                    Recent::Git { rev: Some(r), .. } => {
                        if want == 2 {
                            r.base.is_some()
                        } else {
                            want == 1 && r.base.is_none()
                        }
                    }
                    Recent::Git { rev: None, .. } => want == 0,
                    _ => false,
                }) {
                    screen.recents.add(item.clone());
                }
            }
            screen.recents.add(Recent::Pair(
                r"D:\Projects\firmware\alarm_old.c".into(),
                r"D:\Projects\firmware\alarm.c".into(),
            ));
            render(&mut screen, "recent");
            alternate(&mut screen, "recent-alt");
            screen.action(hwnd, Theme);
            render(&mut screen, "recent-dark");
            screen.action(hwnd, Theme);
            screen.draw_scaled(
                mem,
                RECT {
                    right: 784,
                    bottom: 450,
                    ..Default::default()
                },
                96,
            );
            GdiFlush();
            if let Some(dir) = std::env::var_os("LINEDIFF_CHECK_DIR") {
                let data = std::slice::from_raw_parts(ptr as *const u8, (w * h * 4) as usize);
                std::fs::write(PathBuf::from(dir).join("recent-compact.bgra"), data).unwrap();
            }
            r.action(hwnd, Pin);
            wait(&mut r, hwnd);
            assert!(r.session.base.is_none());
            assert!(r.in_overview());
            r.action(hwnd, File(0));
            wait(&mut r, hwnd);
            assert!(r.doc.data[0].contains("ALARM_TEMP 80"));
            let ntabs = r.tabs.len();
            r.action(hwnd, Worktree);
            wait(&mut r, hwnd);
            assert_workspace(&r);
            assert_eq!(r.tabs.len(), ntabs);
            r.action(hwnd, File(0));
            wait(&mut r, hwnd);
            assert!(r.doc.data[1].contains("ALARM_TEMP 95"));
            r.action(hwnd, CloseTab(r.current_tab.unwrap()));
            assert_workspace(&r);
            assert_eq!(r.tabs.len(), ntabs);
            r.action(hwnd, CloseTabs);
            assert_workspace(&r);
            assert!(r.tabs.is_empty());
        }

        if let Some(path) = std::env::var_os("LINEDIFF_PAGING") {
            let mut r = App::new(Session::new(&[path.into()]).unwrap());
            r.action(hwnd, Commits);
            wait(&mut r, hwnd);
            assert_eq!(r.session.log.len(), PAGE_SIZE);
            assert!(r.session.more);
            render(&mut r, "pages");
            r.action(hwnd, Pin);
            wait(&mut r, hwnd);
            r.action(hwnd, Older);
            wait(&mut r, hwnd);
            assert_eq!(r.session.page, 1);
            assert!(r.in_overview());
            r.action(hwnd, File(0));
            wait(&mut r, hwnd);
            assert_eq!(r.doc.data[0].trim(), "65");
            assert_eq!(r.doc.data[1].trim(), "5");
            r.action(hwnd, PrevCommit);
            wait(&mut r, hwnd);
            assert_eq!(r.session.chosen, Some(PAGE_SIZE - 1));
            assert!(r.in_overview());
            r.action(hwnd, File(0));
            wait(&mut r, hwnd);
            assert_eq!(r.doc.data[1].trim(), "6");
            r.action(hwnd, NextCommit);
            wait(&mut r, hwnd);
            assert!(r.in_overview());
            r.action(hwnd, File(0));
            wait(&mut r, hwnd);
            assert_eq!(r.doc.data[1].trim(), "5");
            let pinned_view = r.doc.data.clone();
            let old_tab = r.current_tab;
            r.action(hwnd, ShowLog);
            r.draw(hwnd, mem);
            tap(&mut r, Newer);
            wait(&mut r, hwnd);
            assert_eq!(r.log_context().page, 0);
            assert_eq!(r.session.page, 1);
            assert!(r.show_log() && r.git_diff());
            assert_eq!(r.doc.data, pinned_view);
            r.draw(hwnd, mem);
            tap(&mut r, Inspect(2));
            wait(&mut r, hwnd);
            assert_eq!(r.current_tab, old_tab);
            assert_eq!(r.file_context().base, r.session.base);
            assert_eq!(r.file_context().chosen, Some(2));
            assert_eq!(r.doc.data, pinned_view);
            r.draw(hwnd, mem);
            tap(&mut r, File(0));
            wait(&mut r, hwnd);
            assert_eq!(r.doc.data[0].trim(), "65");
            assert_eq!(r.doc.data[1].trim(), "63");
            assert_eq!(r.session.chosen, Some(2));
            assert_ne!(r.current_tab, old_tab);
            r.action(hwnd, SelectTab(old_tab.unwrap()));
            assert_eq!(r.doc.data, pinned_view);
        }
        let mut review = review_sample();
        review.show_overview(hwnd, review.session.clone());
        render(&mut review, "review");
        check_navigator(&review);
        alternate(&mut review, "review-dark");
        let before = review.max;
        tap(&mut review, ToggleDetails);
        render(&mut review, "review-files");
        assert!(review.compact_details && review.max < before);
        let drag_list = |a: &mut App, action: Act| {
            let rail = a.hits.iter().find(|p| p.1 == action).unwrap().0;
            let x = rail.left + 3;
            let pos = |y: i32| (x + (y << 16)) as isize;
            a.event(hwnd, WM_LBUTTONDOWN, 1, pos(rail.top + 3));
            a.event(hwnd, WM_MOUSEMOVE, 1, pos(rail.bottom - 1));
            a.event(hwnd, WM_LBUTTONUP, 0, pos(rail.bottom - 1));
            a.draw(hwnd, mem);
            check_navigator(a);
        };
        drag_list(&mut review, LogScroll);
        assert!(review.hits.iter().any(|p| p.1 == Commit(35)));
        assert_eq!(review.list, 0);
        review.log_top = 2;
        review.scroll = 48;
        review.draw(hwnd, mem);
        tap(&mut review, File(0));
        render(&mut review, "review-diff");
        assert!(
            review
                .hits
                .iter()
                .any(|(r, a)| *a == File(0) && r.top == TAB_END + 43)
        );
        check_navigator(&review);
        let hash = review
            .hits
            .iter()
            .find(|item| item.1 == InspectedDetails)
            .unwrap()
            .0;
        assert!(hash.top >= TAB_END && hash.bottom < TAB_END + 39);
        assert!(
            !review
                .hits
                .iter()
                .any(|(r, a)| r.left < review.sidebar && matches!(a, Pin | Overview))
        );
        let pos = click(hash, 8);
        review.event(hwnd, WM_MOUSEMOVE, 0, pos);
        review.event(
            hwnd,
            windows_sys::Win32::UI::Controls::WM_MOUSEHOVER,
            0,
            pos,
        );
        assert!(review.commit_tip && review.hover == InspectedDetails);
        render(&mut review, "commit-tip");
        review.action(hwnd, Theme);
        review.draw(hwnd, mem);
        review.event(hwnd, WM_MOUSEMOVE, 0, pos);
        review.event(
            hwnd,
            windows_sys::Win32::UI::Controls::WM_MOUSEHOVER,
            0,
            pos,
        );
        render(&mut review, "commit-tip-dark");
        review.action(hwnd, Theme);
        review.draw(hwnd, mem);
        review.event(hwnd, windows_sys::Win32::UI::Controls::WM_MOUSELEAVE, 0, 0);
        assert!(!review.commit_tip);
        render(&mut review, "after-tip");
        assert_eq!(review.current_tab, Some(0));
        tap(&mut review, ShowLog);
        render(&mut review, "review-log");
        assert!(review.hits.iter().any(|p| p.1 == Pin));
        assert!(!review.hits.iter().any(|p| p.1 == InspectedDetails));
        check_navigator(&review);
        alternate(&mut review, "review-log-dark");
        tap(&mut review, ShowFiles);
        review.draw(hwnd, mem);
        drag_list(&mut review, FileScroll);
        assert!(review.hits.iter().any(|p| p.1 == File(63)));
        let file_position = review.list;
        tap(&mut review, ShowLog);
        review.draw(hwnd, mem);
        check_navigator(&review);
        assert_eq!(review.log_top, 2);
        tap(&mut review, ShowFiles);
        review.draw(hwnd, mem);
        assert_eq!(review.list, file_position);
        assert!(review.hits.iter().any(|p| p.1 == File(63)));
        assert_eq!(review.log_top, 2);
        tap(&mut review, Overview);
        review.draw(hwnd, mem);
        check_navigator(&review);
        assert!(review.compact_details && review.in_overview());
        assert_eq!(
            (review.scroll, review.log_top, review.session.chosen),
            (48, 2, Some(3))
        );
        assert_eq!(review.tabs.len(), 1);
        review.scroll = review.max;
        render(&mut review, "review-scrolled");
        assert!(review.hits.iter().any(|p| p.1 == File(63)));
        SelectObject(mem, old);
        DeleteObject(bm);
        DeleteDC(mem);
        ReleaseDC(hwnd, dc);
        DestroyWindow(hwnd);
        SetThreadDpiAwarenessContext(old_awareness);
    }
}

// A large history with repeated names, mixed paths and a five-digit total.
// Use an already loaded sample tab so these layout tests do not require Git.
fn review_sample() -> App {
    let mut s = Session::new(&[]).unwrap();
    // All names, paths and IDs below are generated solely for layout tests.
    let subjects = [
        "新增示例数据导入测试",
        "支持按名称筛选示例",
        "修复空列表的键盘导航",
        "调整温度告警阈值并增加回差判断",
        "补充图表时间轴刻度",
        "保存最近使用的图表选项",
        "给折线图添加图例",
        "调整采样周期的默认值",
        "校验示例数据的时间戳",
        "添加英文菜单",
        "移除旧版示例说明",
        "初始化温度计示例",
    ];
    s.log = (0usize..36)
        .map(|i| {
            let day = format!("2026-12-{:02}", 16 - i / 3);
            let author = ["Demo", "Sample", "示例作者", "Demo", "Example Contributors"][i % 5];
            let time = format!("{day} 10:35:00 +0800");
            let title = subjects[i % subjects.len()];
            let id = |i: usize| {
                let mut seed = (i + 25) as u32;
                let mut hash = String::new();
                for _ in 0..5 {
                    seed = seed.wrapping_mul(0x89b3250b).wrapping_add(0x6a11);
                    hash.push_str(&format!("{seed:08x}"));
                }
                hash
            };
            model::Commit {
                id: id(i),
                parents: id(i + 1),
                date: day,
                committed: time.clone(),
                authored: time,
                subject: title.into(),
                author: author.into(),
                committer: author.into(),
                email: "demo@example.invalid".into(),
                committer_email: "demo@example.invalid".into(),
                message: format!("{title}\n\n超过设定温度时开启提示，温度回落后自动解除。").into(),
            }
        })
        .collect();
    s.source = Source::Repo(r"D:\Examples\thermometer".into(), s.log[0].id.clone());
    s.chosen = Some(3);
    let first = [
        ("src/alarm.c", 8, 4),
        ("src/chart/axis.c", 146, 0),
        ("src/chart/legend.c", 97, 0),
        ("CMakeLists.txt", 16, 0),
        ("examples/line/README.md", 5, 0),
        ("examples/line/CMakeLists.txt", 29, 0),
        ("src/data/reader.c", 282, 0),
        ("tests/format/test_labels.c", 76, 0),
        ("examples/curve/main.c", 156, 0),
        ("examples/curve/README.md", 0, 21),
        (
            "tests/compatibility/日期与时间格式测试/chart_time_format_regression_test.c",
            125,
            0,
        ),
    ];
    for (name, added, removed) in first {
        s.files.push(Entry {
            name: name.into(),
            kind: if added == 0 {
                'D'
            } else if removed == 0 {
                'A'
            } else {
                'M'
            },
            stats: Some(Stats { added, removed }),
        });
    }
    let mut remaining = 12480
        - s.files
            .iter()
            .map(|f| f.stats.unwrap().added)
            .sum::<usize>();
    for n in 11..64 {
        let added = remaining / (64 - n);
        remaining -= added;
        s.files.push(Entry {
            name: format!("tests/cases/test_chart_{n:02}.c"),
            kind: 'A',
            stats: Some(Stats { added, removed: 0 }),
        });
    }
    s.summary = (
        Stats {
            added: 12480,
            removed: 25,
        },
        0,
    );
    let mut a = App::new(s);
    a.tabs.push(Tab::new(a.session.clone(), 0));
    a.current_tab = Some(0);
    a.doc = Doc::load(&Session::fixture(), 0, false);
    a.doc.label = [
        "src/alarm.c  (before)".into(),
        "src/alarm.c  (after)".into(),
    ];
    a
}

fn check_navigator(app: &App) {
    assert!(app.sidebar > 0);
    let mut rows = 0;
    for (r, action) in &app.hits {
        match action {
            Commit(_) | Inspect(_) => {
                assert!(app.show_log() && r.right < app.sidebar);
                rows += 1;
            }
            File(_) if app.show_log() => assert!(app.in_overview() && r.left > app.sidebar),
            File(_) => {
                assert!(r.right < app.sidebar);
                rows += 1;
            }
            LogScroll => assert!(app.show_log()),
            FileScroll => assert!(!app.show_log()),
            _ => continue,
        }
        assert_eq!(app.hit(r.left + 2, (r.top + r.bottom) / 2), *action);
    }
    assert_eq!(
        rows,
        if app.show_log() {
            app.log_count
        } else {
            app.file_count
        }
    );
}

#[test]
fn sidebar_switch_keeps_diff_and_scroll_positions() {
    let mut app = review_sample();
    let original = app.session.clone();
    app.scroll = 172;
    app.horiz = 13;
    app.list = 32;
    app.log_top = 7;
    app.dirty = [false, true];
    let doc = app.doc.data.clone();
    for _ in 0..3 {
        unsafe {
            app.switch_list(null_mut(), true);
        }
        assert!(app.show_log() && app.git_diff() && app.nav.pending().is_none());
        assert_eq!(app.sidebar_commit(), Some(3));
        unsafe {
            app.inspect_commit(null_mut(), 3);
        }
        assert!(!app.show_log() && app.git_diff());
        assert!(Arc::ptr_eq(&app.session, &original));
        assert_eq!(app.doc.data, doc);
        assert_eq!(
            (app.scroll, app.horiz, app.list, app.log_top),
            (172, 13, 32, 7)
        );
        assert!(app.dirty[1] && app.tabs.len() == 1 && app.current_tab == Some(0));
    }
}

#[test]
fn compact_header_keeps_revision_clear_of_navigation() {
    unsafe {
        let screen = GetDC(null_mut());
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, 2048, 1200);
        let old = SelectObject(mem, bmp);
        let mut sample = review_sample();
        for dpi in [96, 120, 144, 192] {
            for width in [232, 274, 344, 360, 460] {
                sample.side_width = width;
                sample.draw_scaled(
                    mem,
                    RECT {
                        right: 1024 * dpi / 96,
                        bottom: 600 * dpi / 96,
                        ..Default::default()
                    },
                    dpi,
                );
                let hit = |a| sample.hits.iter().find(|item| item.1 == a).unwrap().0;
                let hash = hit(InspectedDetails);
                assert!(hash.right < hit(NextFile).left && hash.left > 38);
                assert_eq!(sample.hit(hash.left + 3, hash.top + 6), InspectedDetails);
                assert!(sample.hits.iter().all(|(_, a)| *a != Pin));
                if width >= 344 {
                    assert_eq!(hit(File(0)).top, TAB_END + 43);
                }
            }
            prefs::toggle(Language);
            prefs::toggle(Theme);
        }
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
    }
}
#[test]
fn history_and_files_use_separate_views() {
    unsafe {
        let screen = GetDC(null_mut());
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, 1968, 1320);
        let old = SelectObject(mem, bmp);
        let mut sample = review_sample();
        for dpi in [96, 120, 144, 192] {
            for w in [784, 984] {
                let bounds = RECT {
                    right: w * dpi / 96,
                    bottom: 660 * dpi / 96,
                    ..Default::default()
                };
                sample.draw_scaled(mem, bounds, dpi);
                check_navigator(&sample);
                for action in [ShowLog, ShowFiles] {
                    sample.action(null_mut(), action);
                    sample.draw_scaled(mem, bounds, dpi);
                    check_navigator(&sample);
                    assert!(sample.current_tab.is_some());
                    for action in [Worktree, ShowLog, ShowFiles] {
                        let r = sample.hits.iter().find(|p| p.1 == action).unwrap().0;
                        assert_eq!(
                            sample.hit((r.left + r.right) / 2, (r.top + r.bottom) / 2),
                            action
                        );
                    }
                }
                sample.show_overview(null_mut(), sample.session.clone());
                sample.draw_scaled(mem, bounds, dpi);
                check_navigator(&sample);
                assert!(sample.hits.iter().any(|p| p.1 == File(0)));
                sample.scroll = sample.max;
                sample.draw_scaled(mem, bounds, dpi);
                assert!(!matches!(
                    sample.hit(sample.sidebar + 50, TAB_END + 15),
                    File(..)
                ));
                assert!(sample.hits.iter().any(|p| p.1 == File(63)));
                sample.scroll = 0;
                sample.activate_tab(null_mut(), 0);
                assert!(sample.current_tab.is_some());
            }
            prefs::toggle(Language);
            prefs::toggle(Theme);
        }
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
    }
}
#[test]
fn export_guard() {
    let mut d = Doc::load(&Session::fixture(), 0, false);
    d.apply(1, 1, false);
    let p = std::env::temp_dir().join(format!("linediff-test-{}.txt", std::process::id()));
    d.export(1, &p).unwrap();
    assert!(d.export(0, &p).is_err());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), d.data[1]);
    std::fs::remove_file(p).unwrap();
}

unsafe fn wait(app: &mut App, h: HWND) {
    let start = Instant::now();
    while app.loader.pending.is_some() || app.nav.pending().is_some() {
        assert!(start.elapsed().as_secs() < 8);
        std::thread::sleep(std::time::Duration::from_millis(8));
        app.tick(h)
    }
}

#[test]
fn smooth_navigation() {
    let mut a = App::new(Session::fixture());
    a.max = 20000;
    a.move_by(45);
    a.move_by(18);
    assert_eq!(a.dest, 63);
    assert!(a.motion.is_some());
    let now = Instant::now();
    a.motion = Some((now - std::time::Duration::from_millis(35), 0, 110));
    unsafe { a.tick(null_mut()) };
    assert!(a.scroll > 0 && a.scroll < 63);
    a.motion = Some((now - std::time::Duration::from_millis(130), 0, 110));
    unsafe { a.tick(null_mut()) };
    assert_eq!(a.scroll, 63);
    assert!(a.motion.is_none());
    a.step(true);
    assert_eq!(a.active, Some(0));
    a.step(false);
    assert_eq!(a.active, Some(a.doc.blocks.len() - 1));
}
#[test]
fn prefix_offsets() {
    let mut d = Doc {
        data: [
            "one\n2\n3\n4\n5\n6\n7\n".into(),
            "one\n3\n4\nAA\nBB\n5\n6\n".into(),
        ],
        ..Default::default()
    };
    d.build(false);
    assert_eq!(d.total, [9, 9]);
    assert_eq!(
        d.blocks.iter().map(|v| v.start[0]).collect::<Vec<_>>(),
        [1, 4, 8]
    );
}

#[test]
fn folding_preserves_marks_and_positions() {
    let mut d = Doc {
        data: [
            format!("{}abc\nmore\n{}z\n", "x\n".repeat(50), "y\n".repeat(40)),
            format!("{}abd\n{}z\nnew\n", "x\n".repeat(50), "y\n".repeat(40)),
        ],
        ..Default::default()
    };
    d.build(false);
    let total = d.total;
    let before = d.rows[0][50].marks.clone();
    assert!(!before.is_empty());
    d.refold(true);
    assert_eq!(d.rows[0][7].marks, before);
    assert_eq!(
        d.stats,
        Stats {
            added: 2,
            removed: 2
        }
    );
    assert_eq!(d.blocks[0].start, [7, 7]);
    assert_eq!(d.blocks[1].start, [16, 17]);
    let mut rebuilt = Doc {
        data: d.data.clone(),
        ..Default::default()
    };
    rebuilt.build(true);
    assert_eq!(d.total, rebuilt.total);
    assert_eq!(d.blocks[1].start, rebuilt.blocks[1].start);
    d.refold(false);
    assert_eq!(d.rows[0][50].marks, before);
    assert_eq!(d.total, total);
}

#[test]
fn counts_for_binary_and_spaced_paths() {
    let files=crate::model::entries(b":100644 100644 1234 5678 M\0a\tb.c\0:100644 100644 1234 5678 M\0img.raw\x003\t2\ta\tb.c\0-\t-\timg.raw\0").unwrap();
    assert_eq!(
        files[0].stats,
        Some(Stats {
            added: 3,
            removed: 2
        })
    );
    assert!(files[1].stats.is_none());
}

#[test]
fn scaled_render() {
    unsafe {
        let dc = GetDC(null_mut());
        let mut app = App::new(Session::fixture());
        for dpi in [96, 120, 144, 192] {
            let w = 984 * dpi / 96;
            let h = 660 * dpi / 96;
            let mem = CreateCompatibleDC(dc);
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as _,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut ptr = null_mut();
            let bm = CreateDIBSection(dc, &bi, 0, &mut ptr, null_mut(), 0);
            assert!(!ptr.is_null());
            let old = SelectObject(mem, bm);
            let size = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            app.draw_scaled(mem, size, dpi);
            check_chrome(&app, 984);
            GdiFlush();
            let data = std::slice::from_raw_parts(ptr as *const u8, (w * h * 4) as usize);
            let mut boundary = 0;
            for y in ((HEADER + 288) * dpi / 96)..((HEADER + 357) * dpi / 96) {
                for x in (480 * dpi / 96)..(504 * dpi / 96) {
                    let r = data[((y * w + x) * 4 + 2) as usize];
                    if (194..255).contains(&r) {
                        boundary += 1;
                    }
                }
            }
            assert!(
                (55 * dpi / 96..=100 * dpi / 96).contains(&boundary),
                "dpi={dpi} edge={boundary}"
            );
            if let Some(path) = std::env::var_os("LINEDIFF_CHECK_DIR") {
                std::fs::write(PathBuf::from(path).join(format!("scale{dpi}.bgra")), data).unwrap();
            }
            SelectObject(mem, old);
            DeleteObject(bm);
            DeleteDC(mem);
        }
        ReleaseDC(null_mut(), dc);
    }
}

#[test]
fn fractional_wheel() {
    let mut a = App::new(Session::new(&[]).unwrap());
    a.max = 10000;
    for _ in 0..120 {
        a.wheel_scroll(-1)
    }
    assert_eq!(a.scroll, 3 * a.lh());
    assert_eq!(a.dest, a.scroll);
    assert!(a.motion.is_none());
    for _ in 0..8 {
        a.wheel_scroll(15)
    }
    assert_eq!(a.scroll, 0);
    a.wheel_scroll(-120);
    assert_eq!(a.dest, 3 * a.lh());
    assert!(a.motion.is_some());
}

#[test]
fn unicode_selection_and_fold() {
    let mut a = App::new(Session::fixture());
    let text = "甲\t变量_2 = 42;\n第二行\n".to_owned() + &"abc\n".repeat(20) + "结束";
    a.doc.data = [text.clone(), text.clone()];
    a.doc.build(true);
    a.hits = vec![
        (
            RECT {
                left: 12,
                right: 600,
                top: 80,
                bottom: 104,
            },
            Text(0, 0),
        ),
        (
            RECT {
                left: 12,
                right: 600,
                top: 104,
                bottom: 128,
            },
            Text(0, 1),
        ),
    ];
    for dpi in [96, 120, 144, 192] {
        a.cell = dpi / 12;
        let x = |col| 12 * dpi / 96 + col * (dpi / 12);
        a.select_at(Text(0, 0), x(4), dpi, false, true);
        assert_eq!(a.selection.unwrap().text(&a.doc, false), "变量_2");
        a.select_at(Text(0, 0), x(2), dpi, false, false);
        a.select_at(Text(0, 1), x(4), dpi, true, false);
        assert_eq!(
            a.selection.unwrap().text(&a.doc, false),
            "\t变量_2 = 42;\r\n第二"
        );
    }
    a.select_all();
    assert_eq!(
        a.selection.unwrap().text(&a.doc, false),
        text.replace('\n', "\r\n")
    );
}

#[test]
fn selection_across_unified_changes() {
    let mut d = Doc {
        data: [
            "old\nsame\nold2\nlast\n".into(),
            "new\nextra\nsame\nlast\ninsert\n".into(),
        ],
        ..Default::default()
    };
    d.build(false);
    for n in 0..d.total[1] as usize {
        let (side, row) = d.row_at(true, 0, n);
        assert_eq!(d.visual_line(true, side, row), n)
    }
    let sel = Selection {
        side: 0,
        anchor: Pos { line: 0, col: 1 },
        tip: Pos {
            line: d.total[1] as usize - 1,
            col: 3,
        },
        lines: false,
    };
    assert_eq!(
        sel.text(&d, true),
        "ld\r\nnew\r\nextra\r\nsame\r\nold2\r\nlast\r\nins"
    );
}

#[test]
fn tab_identity_uses_paths_and_revisions() {
    let mut a = Session::new(&[]).unwrap();
    a.source = Source::Repo("repo".into(), "12345678".into());
    a.files.clear();
    for name in ["src/main.c", "tests/main.c"] {
        a.files.push(Entry {
            name: name.into(),
            kind: 'M',
            stats: None,
        });
    }
    let t = Tab::new(Arc::new(a.clone()), 1);
    assert!(!t.matches(&a, 0));
    assert!(t.matches(&a, 1));
    a.files.reverse();
    assert!(t.matches(&a, 0));
    a.log.push(model::Commit {
        id: "1234567890".into(),
        parents: "1111111111".into(),
        ..Default::default()
    });
    a.chosen = Some(0);
    assert!(!t.matches(&a, 0));
    let rev = Tab::new(Arc::new(a.clone()), 0);
    a.base = Some("2222222222".to_owned());
    assert!(!rev.matches(&a, 0));
}

#[test]
fn commit_message_keeps_paragraphs() {
    let mut c = model::Commit {
        message: "标题\n没有空行的正文\n\n- 第二段".into(),
        ..Default::default()
    };
    assert_eq!(c.body(), "没有空行的正文\n\n- 第二段");
    c.message = "标题\r\n\r\n    code();".into();
    assert_eq!(c.body(), "    code();");
    c.message = "只有一行".into();
    assert!(c.body().is_empty());
}

fn assert_workspace(app: &App) {
    assert!(app.in_overview());
    assert!(app.session.workspace.is_some());
    assert!(app.current_tab.is_none() && app.selected_file().is_none());
    assert!(app.doc.label[0].is_empty() && app.doc.blocks.is_empty());
    assert!(app.doc.data.iter().all(String::is_empty));
}

#[test]
fn project_opens_on_overview() {
    let Some(path) = std::env::var_os("LINEDIFF_CHECK_GIT") else {
        return;
    };
    let mut app = App::new(Session::new(&[]).unwrap());
    let loaded = jobs::Task {
        seq: 0,
        query: Query::Open(vec![path.into()]),
        current: app.session.clone(),
        old_file: Some(0),
        fold: false,
    }
    .load()
    .unwrap();
    assert_eq!(loaded.file, None);
    unsafe {
        app.accept_loaded(null_mut(), loaded, false, false);
    }
    assert_workspace(&app);
    assert!(app.tabs.is_empty());
    let info = app.session.workspace.as_ref().unwrap();
    if app.session.files.len() == 4 && app.session.files.iter().any(|e| e.name == "温度 test.h") {
        assert_eq!(
            (info.modified, info.added, info.removed, info.untracked),
            (1, 1, 1, 1)
        );
    }
}

#[test]
fn missing_file_refresh_returns_to_project() {
    let Some(path) = std::env::var_os("LINEDIFF_CHECK_GIT") else {
        return;
    };
    let mut session = Session::new(&[path.into()]).unwrap();
    // Model a file which has just disappeared from the tracked changes.
    session.files.push(Entry {
        name: "no-longer-modified.txt".into(),
        kind: 'M',
        stats: None,
    });
    let index = session.files.len() - 1;
    let loaded = jobs::Task {
        seq: 0,
        query: Query::Refresh,
        current: Arc::new(session),
        old_file: Some(index),
        fold: false,
    }
    .load()
    .unwrap();
    assert!(!loaded.session.files.is_empty());
    assert!(loaded.file.is_none());
    assert!(loaded.doc.data.iter().all(String::is_empty));
}

#[test]
fn welcome_starts_without_a_comparison() {
    let app = App::new(Session::new(&[]).unwrap());
    assert!(app.tabs.is_empty() && app.session.files.is_empty());
    assert!(app.doc.label.iter().all(String::is_empty));
    assert_eq!(app.selected_file(), None);
    assert!(app.session.paths().is_empty());
    assert_eq!(app.title(), "LineDiff");
}

fn check_chrome(app: &App, w: i32) {
    for (i, a) in [WinMin, WinMax, WinClose].into_iter().enumerate() {
        let x = w - frame::CONTROLS + i as i32 * frame::BUTTON_WIDTH + frame::BUTTON_WIDTH / 2;
        assert_eq!(app.hit(x, 21), a, "w={w} x={x}");
        assert_eq!(app.hits.iter().filter(|v| v.1 == a).count(), 1);
    }
    for (r, act) in app
        .hits
        .iter()
        .filter(|(r, a)| r.top < TOOLS && !matches!(a, WinMin | WinMax | WinClose))
    {
        assert!(
            r.right <= w - frame::CONTROLS,
            "{act:?} overlaps the window controls at {w}"
        );
    }
    let mut gap = 0;
    let mut best = 0;
    for x in 0..w - frame::CONTROLS {
        if app.hit(x, 21) == Nothing {
            gap += 1;
            best = best.max(gap);
        } else {
            gap = 0;
        }
    }
    assert!(best >= 48, "not enough space to drag: {best} at w={w}");
}
