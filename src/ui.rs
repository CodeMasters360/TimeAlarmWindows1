#![allow(deprecated)]

use crate::autostart;
use crate::clock;
use crate::instance;
use crate::model::{
    fmt_countdown, fmt_stopwatch, fmt_until, Alarm, AlarmBook, Countdown, Repeat, Ring, Settings,
    Stopwatch, SNOOZE_CHOICES,
};
use crate::power;
use crate::sound;
use crate::storage;
use native_windows_gui as nwg;
use std::cell::{Cell, RefCell};
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Instant;
use winapi::shared::windef::RECT;
use winapi::um::wingdi::{GetDeviceCaps, LOGPIXELSX};
use winapi::um::winuser::{
    AdjustWindowRectEx, GetClientRect, GetDC, GetSystemMetrics, GetWindowLongW, ReleaseDC,
    SetForegroundWindow, SetProcessDPIAware, SetWindowPos, ShowWindow, GWL_EXSTYLE, GWL_STYLE,
    HWND_TOPMOST, SM_CXSCREEN, SM_CXSMICON, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SW_RESTORE, SW_SHOW,
};

pub const WINDOW_TITLE: &str = "Alarm Clock";
const RING_TITLE: &str = "Alarm!";
const RAW_HANDLER_ID: usize = 0x10001;
const TIMER_IDLE_HINT: &str = "Pick a preset or type a duration, then press Start";
const ALARM_HINT: &str =
    "Repeating alarms start on the selected date. Double-click an alarm to turn it on or off.";
const WHITE: [u8; 3] = [255, 255, 255];
const CLIENT_W: i32 = 540;
const CLIENT_H: i32 = 520;
const HEADER_H: i32 = 84;
const MARGIN: i32 = 10;
const PRESET_SECS: [u64; 6] = [60, 300, 600, 900, 1800, 3600];
const PRESET_NAMES: [&str; 6] = ["1 min", "5 min", "10 min", "15 min", "30 min", "1 hour"];

static SCALE: OnceLock<f32> = OnceLock::new();

fn detect_scale() -> f32 {
    unsafe {
        let hdc = GetDC(null_mut());
        if hdc.is_null() {
            return 1.0;
        }
        let dpi = GetDeviceCaps(hdc, LOGPIXELSX);
        ReleaseDC(null_mut(), hdc);
        if dpi <= 0 {
            1.0
        } else {
            dpi as f32 / 96.0
        }
    }
}

fn scale() -> f32 {
    *SCALE.get_or_init(|| 1.0)
}

fn px(v: i32) -> i32 {
    (v as f32 * scale()).round() as i32
}

struct State {
    book: AlarmBook,
    settings: Settings,
    countdown: Countdown,
    stopwatch: Stopwatch,
    ringing: Vec<String>,
    awake_on: bool,
    last_tip: String,
    last_timer_text: String,
    last_sw_text: String,
    last_clock: String,
    last_date: String,
    last_next: String,
}

impl Default for State {
    fn default() -> State {
        State {
            book: AlarmBook::new(),
            settings: Settings::default(),
            countdown: Countdown::default(),
            stopwatch: Stopwatch::default(),
            ringing: Vec::new(),
            awake_on: false,
            last_tip: String::new(),
            last_timer_text: String::new(),
            last_sw_text: String::new(),
            last_clock: String::new(),
            last_date: String::new(),
            last_next: String::new(),
        }
    }
}

#[derive(Default)]
struct App {
    state: RefCell<State>,
    fast_on: Cell<bool>,

    icon: nwg::Icon,
    tray_icon: nwg::Icon,
    font_normal: nwg::Font,
    font_bold: nwg::Font,
    font_input: nwg::Font,
    font_clock: nwg::Font,
    font_digits: nwg::Font,
    font_ring: nwg::Font,

    window: nwg::Window,
    lbl_clock: nwg::Label,
    lbl_date: nwg::Label,
    lbl_next_title: nwg::Label,
    lbl_next: nwg::Label,
    tabs: nwg::TabsContainer,
    tab_alarm: nwg::Tab,
    tab_timer: nwg::Tab,
    tab_stopwatch: nwg::Tab,
    tab_settings: nwg::Tab,

    alarm_list: nwg::ListView,
    hdr_new: nwg::Label,
    lbl_label: nwg::Label,
    in_label: nwg::TextInput,
    lbl_date_f: nwg::Label,
    date: nwg::DatePicker,
    lbl_time: nwg::Label,
    cb_hour: nwg::ComboBox<String>,
    lbl_colon: nwg::Label,
    cb_minute: nwg::ComboBox<String>,
    lbl_repeat: nwg::Label,
    cb_repeat: nwg::ComboBox<String>,
    day_checks: [nwg::CheckBox; 7],
    btn_add: nwg::Button,
    btn_toggle: nwg::Button,
    btn_delete: nwg::Button,
    lbl_status: nwg::Label,

    lbl_timer: nwg::Label,
    presets: [nwg::Button; 6],
    lbl_th: nwg::Label,
    lbl_tm: nwg::Label,
    lbl_ts: nwg::Label,
    in_th: nwg::TextInput,
    in_tm: nwg::TextInput,
    in_ts: nwg::TextInput,
    btn_timer_start: nwg::Button,
    btn_timer_reset: nwg::Button,
    lbl_timer_hint: nwg::Label,

    lbl_sw: nwg::Label,
    btn_sw_start: nwg::Button,
    btn_sw_lap: nwg::Button,
    btn_sw_reset: nwg::Button,
    sw_laps: nwg::ListView,

    hdr_startup: nwg::Label,
    hdr_sleep: nwg::Label,
    hdr_window: nwg::Label,
    hdr_alarm: nwg::Label,
    chk_autostart: nwg::CheckBox,
    chk_awake_alarms: nwg::CheckBox,
    chk_awake_timers: nwg::CheckBox,
    chk_tray: nwg::CheckBox,
    lbl_snooze: nwg::Label,
    cb_snooze: nwg::ComboBox<String>,
    lbl_minutes: nwg::Label,
    btn_exit: nwg::Button,
    lbl_info: nwg::Label,

    tray: nwg::TrayNotification,
    tray_menu: nwg::Menu,
    mi_open: nwg::MenuItem,
    mi_stop: nwg::MenuItem,
    mi_sep: nwg::MenuSeparator,
    mi_exit: nwg::MenuItem,

    ring_win: nwg::Window,
    ring_label: nwg::Label,
    ring_snooze: nwg::Button,
    ring_dismiss: nwg::Button,

    timer_slow: nwg::Timer,
    timer_fast: nwg::Timer,
}

type Rect4 = (i32, i32, i32, i32);

fn load_icon(size: Option<(u32, u32)>) -> nwg::Icon {
    let mut icon = nwg::Icon::default();
    let embedded = match nwg::EmbedResource::load(None) {
        Ok(embed) => nwg::Icon::builder()
            .source_embed(Some(&embed))
            .source_embed_id(1)
            .size(size)
            .strict(false)
            .build(&mut icon)
            .is_ok(),
        Err(_) => false,
    };
    if !embedded {
        let _ = nwg::Icon::builder()
            .source_system(Some(nwg::OemIcon::Information))
            .build(&mut icon);
    }
    icon
}

fn make_font(family: &str, size: i32, weight: u32) -> Result<nwg::Font, nwg::NwgError> {
    let mut font = nwg::Font::default();
    nwg::Font::builder()
        .family(family)
        .size_absolute(px(size).max(1) as u32)
        .weight(weight)
        .build(&mut font)?;
    Ok(font)
}

fn label<P: Into<nwg::ControlHandle>>(
    out: &mut nwg::Label,
    parent: P,
    text: &str,
    r: Rect4,
    font: &nwg::Font,
    align: nwg::HTextAlign,
) -> Result<(), nwg::NwgError> {
    nwg::Label::builder()
        .text(text)
        .position((px(r.0), px(r.1)))
        .size((px(r.2), px(r.3)))
        .font(Some(font))
        .h_align(align)
        .v_align(nwg::VTextAlign::Center)
        .background_color(Some(WHITE))
        .parent(parent)
        .build(out)
}

fn button<P: Into<nwg::ControlHandle>>(
    out: &mut nwg::Button,
    parent: P,
    text: &str,
    r: Rect4,
    font: Option<&nwg::Font>,
) -> Result<(), nwg::NwgError> {
    nwg::Button::builder()
        .text(text)
        .position((px(r.0), px(r.1)))
        .size((px(r.2), px(r.3)))
        .font(font)
        .parent(parent)
        .build(out)
}

fn check<P: Into<nwg::ControlHandle>>(
    out: &mut nwg::CheckBox,
    parent: P,
    text: &str,
    r: Rect4,
    on: bool,
) -> Result<(), nwg::NwgError> {
    let state = if on {
        nwg::CheckBoxState::Checked
    } else {
        nwg::CheckBoxState::Unchecked
    };
    nwg::CheckBox::builder()
        .text(text)
        .position((px(r.0), px(r.1)))
        .size((px(r.2), px(r.3)))
        .check_state(state)
        .background_color(Some(WHITE))
        .parent(parent)
        .build(out)
}

fn two_digit_list(count: usize) -> Vec<String> {
    (0..count).map(|i| format!("{:02}", i)).collect()
}

fn checked(c: &nwg::CheckBox) -> bool {
    c.check_state() == nwg::CheckBoxState::Checked
}

fn set_check(c: &nwg::CheckBox, on: bool) {
    c.set_check_state(if on {
        nwg::CheckBoxState::Checked
    } else {
        nwg::CheckBoxState::Unchecked
    });
}

fn add_columns(list: &nwg::ListView, titles: &[&str], widths: &[i32]) {
    for (i, title) in titles.iter().enumerate() {
        list.insert_column(nwg::InsertListViewColumn {
            index: Some(i as i32),
            fmt: Some(nwg::ListViewColumnFlags::LEFT),
            width: Some(px(widths[i])),
            text: Some(title.to_string()),
        });
    }
}

fn make_list<P: Into<nwg::ControlHandle>>(
    out: &mut nwg::ListView,
    parent: P,
    r: Rect4,
) -> Result<(), nwg::NwgError> {
    nwg::ListView::builder()
        .parent(parent)
        .position((px(r.0), px(r.1)))
        .size((px(r.2), px(r.3)))
        .list_style(nwg::ListViewStyle::Detailed)
        .flags(
            nwg::ListViewFlags::VISIBLE
                | nwg::ListViewFlags::SINGLE_SELECTION
                | nwg::ListViewFlags::ALWAYS_SHOW_SELECTION
                | nwg::ListViewFlags::TAB_STOP,
        )
        .ex_flags(nwg::ListViewExFlags::FULL_ROW_SELECT)
        .build(out)?;
    out.set_headers_enabled(true);
    Ok(())
}

fn fit_window(win: &nwg::Window, client_w: i32, client_h: i32) {
    if let Some(h) = win.handle.hwnd() {
        unsafe {
            let style = GetWindowLongW(h, GWL_STYLE) as u32;
            let ex_style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: px(client_w),
                bottom: px(client_h),
            };
            AdjustWindowRectEx(&mut rc, style, 0, ex_style);
            let w = rc.right - rc.left;
            let height = rc.bottom - rc.top;
            let x = ((GetSystemMetrics(SM_CXSCREEN) - w) / 2).max(0);
            let y = ((GetSystemMetrics(SM_CYSCREEN) - height) / 2).max(0);
            SetWindowPos(
                h,
                null_mut(),
                x,
                y,
                w,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

fn alarm_row(a: &Alarm) -> [String; 5] {
    let date = match a.next {
        Some(n) if a.enabled => clock::DateTime::from_secs(n).date.to_text(),
        _ => a.date.to_text(),
    };
    [
        if a.enabled { "On" } else { "Off" }.to_string(),
        format!("{:02}:{:02}", a.hour, a.minute),
        date,
        a.repeat_text(),
        a.label.clone(),
    ]
}

impl App {
    fn build(start_hidden: bool) -> Result<Rc<App>, nwg::NwgError> {
        let mut app = App::default();
        let data = storage::load();
        {
            let mut st = app.state.borrow_mut();
            st.settings = data.settings;
            st.book = data.book;
        }

        nwg::Font::set_global_default(Some(make_font("Segoe UI", 13, 400)?));
        app.font_normal = make_font("Segoe UI", 13, 400)?;
        app.font_bold = make_font("Segoe UI Semibold", 13, 400)?;
        app.font_input = make_font("Segoe UI", 17, 400)?;
        app.font_clock = make_font("Segoe UI Light", 40, 300)?;
        app.font_digits = make_font("Segoe UI Light", 58, 300)?;
        app.font_ring = make_font("Segoe UI Semibold", 20, 400)?;

        app.icon = load_icon(None);
        let small = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
        app.tray_icon = load_icon(Some((small, small)));

        nwg::Window::builder()
            .flags(nwg::WindowFlags::WINDOW | nwg::WindowFlags::MINIMIZE_BOX)
            .size((px(CLIENT_W), px(CLIENT_H)))
            .position((px(200), px(100)))
            .title(WINDOW_TITLE)
            .icon(Some(&app.icon))
            .build(&mut app.window)?;
        fit_window(&app.window, CLIENT_W, CLIENT_H);

        app.build_header()?;

        nwg::TabsContainer::builder()
            .parent(&app.window)
            .position((px(MARGIN), px(HEADER_H)))
            .size((px(CLIENT_W - 2 * MARGIN), px(CLIENT_H - HEADER_H - MARGIN)))
            .font(Some(&app.font_normal))
            .build(&mut app.tabs)?;
        nwg::Tab::builder()
            .text("Alarms")
            .parent(&app.tabs)
            .build(&mut app.tab_alarm)?;
        nwg::Tab::builder()
            .text("Timer")
            .parent(&app.tabs)
            .build(&mut app.tab_timer)?;
        nwg::Tab::builder()
            .text("Stopwatch")
            .parent(&app.tabs)
            .build(&mut app.tab_stopwatch)?;
        nwg::Tab::builder()
            .text("Settings")
            .parent(&app.tabs)
            .build(&mut app.tab_settings)?;

        let (pw, ph) = app.page_size();
        app.build_alarm_tab(pw, ph)?;
        app.build_timer_tab(pw)?;
        app.build_stopwatch_tab(pw, ph)?;
        app.build_settings_tab(pw)?;
        app.build_tray()?;
        app.build_ring_window()?;

        nwg::Timer::builder()
            .parent(&app.window)
            .interval(1000)
            .stopped(false)
            .build(&mut app.timer_slow)?;
        nwg::Timer::builder()
            .parent(&app.window)
            .interval(100)
            .stopped(true)
            .build(&mut app.timer_fast)?;

        app.apply_initial_values();
        let app = Rc::new(app);
        app.refresh_alarm_list();
        app.set_status(ALARM_HINT);
        app.refresh_status();
        app.refresh_clock();
        app.refresh_timer_ui();
        app.refresh_stopwatch_ui();
        app.update_awake();
        app.update_tip();

        if !start_hidden {
            app.show_main();
        }
        Ok(app)
    }

    fn page_size(&self) -> (i32, i32) {
        let fallback = (
            CLIENT_W - 2 * MARGIN - 12,
            CLIENT_H - HEADER_H - MARGIN - 40,
        );
        if let Some(h) = self.tab_alarm.handle.hwnd() {
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            unsafe {
                GetClientRect(h, &mut rc);
            }
            let s = scale();
            let w = (rc.right as f32 / s) as i32;
            let height = (rc.bottom as f32 / s) as i32;
            if w >= 300 && height >= 260 {
                return (w, height);
            }
        }
        fallback
    }

    fn build_header(&mut self) -> Result<(), nwg::NwgError> {
        let w = &self.window;
        label(
            &mut self.lbl_clock,
            w,
            "00:00:00",
            (16, 6, 270, 54),
            &self.font_clock,
            nwg::HTextAlign::Left,
        )?;
        label(
            &mut self.lbl_date,
            w,
            "",
            (20, 58, 270, 22),
            &self.font_normal,
            nwg::HTextAlign::Left,
        )?;
        label(
            &mut self.lbl_next_title,
            w,
            "NEXT ALARM",
            (290, 12, CLIENT_W - 290 - 16, 20),
            &self.font_bold,
            nwg::HTextAlign::Right,
        )?;
        label(
            &mut self.lbl_next,
            w,
            "",
            (260, 34, CLIENT_W - 260 - 16, 44),
            &self.font_normal,
            nwg::HTextAlign::Right,
        )?;
        Ok(())
    }

    fn build_alarm_tab(&mut self, pw: i32, ph: i32) -> Result<(), nwg::NwgError> {
        let t = &self.tab_alarm;
        let m = MARGIN;
        let list_w = pw - 2 * m;
        let list_h = (ph - 262).max(90);
        make_list(&mut self.alarm_list, t, (m, m, list_w, list_h))?;
        let fixed = [50, 62, 96, 130];
        let last = (list_w - fixed.iter().sum::<i32>() - 26).max(60);
        add_columns(
            &self.alarm_list,
            &["On", "Time", "Date", "Repeat", "Label"],
            &[fixed[0], fixed[1], fixed[2], fixed[3], last],
        );

        let y0 = m + list_h + 10;
        label(
            &mut self.hdr_new,
            t,
            "New alarm",
            (m, y0, 220, 20),
            &self.font_bold,
            nwg::HTextAlign::Left,
        )?;

        let r0 = y0 + 26;
        label(
            &mut self.lbl_label,
            t,
            "Label",
            (m, r0, 56, 26),
            &self.font_normal,
            nwg::HTextAlign::Left,
        )?;
        nwg::TextInput::builder()
            .position((px(m + 60), px(r0)))
            .size((px(pw - 2 * m - 60), px(26)))
            .parent(t)
            .build(&mut self.in_label)?;

        let r1 = r0 + 34;
        label(
            &mut self.lbl_date_f,
            t,
            "Date",
            (m, r1, 56, 26),
            &self.font_normal,
            nwg::HTextAlign::Left,
        )?;
        nwg::DatePicker::builder()
            .position((px(m + 60), px(r1)))
            .size((px(132), px(26)))
            .format(Some("yyyy-MM-dd"))
            .parent(t)
            .build(&mut self.date)?;
        label(
            &mut self.lbl_time,
            t,
            "Time",
            (m + 214, r1, 40, 26),
            &self.font_normal,
            nwg::HTextAlign::Left,
        )?;
        nwg::ComboBox::builder()
            .collection(two_digit_list(24))
            .selected_index(Some(0))
            .position((px(m + 256), px(r1)))
            .size((px(58), px(220)))
            .parent(t)
            .build(&mut self.cb_hour)?;
        label(
            &mut self.lbl_colon,
            t,
            ":",
            (m + 316, r1, 10, 26),
            &self.font_normal,
            nwg::HTextAlign::Center,
        )?;
        nwg::ComboBox::builder()
            .collection(two_digit_list(60))
            .selected_index(Some(0))
            .position((px(m + 328), px(r1)))
            .size((px(58), px(220)))
            .parent(t)
            .build(&mut self.cb_minute)?;

        let r2 = r1 + 34;
        label(
            &mut self.lbl_repeat,
            t,
            "Repeat",
            (m, r2, 56, 26),
            &self.font_normal,
            nwg::HTextAlign::Left,
        )?;
        let names: Vec<String> = Repeat::ALL
            .iter()
            .map(|r| r.menu_name().to_string())
            .collect();
        nwg::ComboBox::builder()
            .collection(names)
            .selected_index(Some(0))
            .position((px(m + 60), px(r2)))
            .size((px(190), px(220)))
            .parent(t)
            .build(&mut self.cb_repeat)?;

        let r3 = r2 + 34;
        let day_w = (pw - 2 * m) / 7;
        for (i, c) in self.day_checks.iter_mut().enumerate() {
            check(
                c,
                t,
                clock::WEEKDAY_NAMES[i],
                (m + i as i32 * day_w, r3, day_w - 2, 24),
                false,
            )?;
        }

        let r4 = r3 + 32;
        let bw = (pw - 2 * m - 16) / 3;
        button(
            &mut self.btn_add,
            t,
            "Add alarm",
            (m, r4, bw, 32),
            Some(&self.font_bold),
        )?;
        button(
            &mut self.btn_toggle,
            t,
            "Turn on / off",
            (m + bw + 8, r4, bw, 32),
            None,
        )?;
        button(
            &mut self.btn_delete,
            t,
            "Delete",
            (m + 2 * (bw + 8), r4, bw, 32),
            None,
        )?;

        let r5 = r4 + 38;
        label(
            &mut self.lbl_status,
            t,
            "",
            (m, r5, pw - 2 * m, 36),
            &self.font_normal,
            nwg::HTextAlign::Left,
        )?;
        Ok(())
    }

    fn build_timer_tab(&mut self, pw: i32) -> Result<(), nwg::NwgError> {
        let t = &self.tab_timer;
        let m = MARGIN;
        label(
            &mut self.lbl_timer,
            t,
            "00:05:00",
            (m, 12, pw - 2 * m, 84),
            &self.font_digits,
            nwg::HTextAlign::Center,
        )?;

        let gap = 6;
        let pbw = (pw - 2 * m - 5 * gap) / 6;
        for (i, b) in self.presets.iter_mut().enumerate() {
            button(
                b,
                t,
                PRESET_NAMES[i],
                (m + i as i32 * (pbw + gap), 106, pbw, 28),
                None,
            )?;
        }

        let col_w = 92;
        let col_gap = 14;
        let x0 = (pw - (3 * col_w + 2 * col_gap)) / 2;
        let heads: [(&mut nwg::Label, &str); 3] = [
            (&mut self.lbl_th, "Hours"),
            (&mut self.lbl_tm, "Minutes"),
            (&mut self.lbl_ts, "Seconds"),
        ];
        for (i, (l, text)) in heads.into_iter().enumerate() {
            label(
                l,
                t,
                text,
                (x0 + i as i32 * (col_w + col_gap), 152, col_w, 20),
                &self.font_normal,
                nwg::HTextAlign::Center,
            )?;
        }
        let inputs: [(&mut nwg::TextInput, &str); 3] = [
            (&mut self.in_th, "0"),
            (&mut self.in_tm, "5"),
            (&mut self.in_ts, "0"),
        ];
        for (i, (input, text)) in inputs.into_iter().enumerate() {
            nwg::TextInput::builder()
                .text(text)
                .limit(3)
                .font(Some(&self.font_input))
                .flags(
                    nwg::TextInputFlags::VISIBLE
                        | nwg::TextInputFlags::NUMBER
                        | nwg::TextInputFlags::TAB_STOP,
                )
                .align(nwg::HTextAlign::Center)
                .position((px(x0 + i as i32 * (col_w + col_gap)), px(176)))
                .size((px(col_w), px(34)))
                .parent(t)
                .build(input)?;
        }

        let bx = (pw - 296) / 2;
        button(
            &mut self.btn_timer_start,
            t,
            "Start",
            (bx, 230, 140, 40),
            Some(&self.font_bold),
        )?;
        button(
            &mut self.btn_timer_reset,
            t,
            "Reset",
            (bx + 156, 230, 140, 40),
            None,
        )?;
        label(
            &mut self.lbl_timer_hint,
            t,
            TIMER_IDLE_HINT,
            (m, 284, pw - 2 * m, 24),
            &self.font_normal,
            nwg::HTextAlign::Center,
        )?;
        Ok(())
    }

    fn build_stopwatch_tab(&mut self, pw: i32, ph: i32) -> Result<(), nwg::NwgError> {
        let t = &self.tab_stopwatch;
        let m = MARGIN;
        label(
            &mut self.lbl_sw,
            t,
            "00:00:00.00",
            (m, 12, pw - 2 * m, 84),
            &self.font_digits,
            nwg::HTextAlign::Center,
        )?;
        let bw = 130;
        let gap = 14;
        let x0 = (pw - (3 * bw + 2 * gap)) / 2;
        button(
            &mut self.btn_sw_start,
            t,
            "Start",
            (x0, 108, bw, 40),
            Some(&self.font_bold),
        )?;
        button(
            &mut self.btn_sw_lap,
            t,
            "Lap",
            (x0 + bw + gap, 108, bw, 40),
            None,
        )?;
        button(
            &mut self.btn_sw_reset,
            t,
            "Reset",
            (x0 + 2 * (bw + gap), 108, bw, 40),
            None,
        )?;
        let list_h = (ph - 162 - m).max(80);
        make_list(&mut self.sw_laps, t, (m, 160, pw - 2 * m, list_h))?;
        let last = (pw - 2 * m - 70 - 150 - 26).max(60);
        add_columns(
            &self.sw_laps,
            &["Lap", "Lap time", "Total"],
            &[70, 150, last],
        );
        Ok(())
    }

    fn build_settings_tab(&mut self, pw: i32) -> Result<(), nwg::NwgError> {
        let t = &self.tab_settings;
        let m = MARGIN;
        let s = self.state.borrow().settings.clone();
        let w = pw - 2 * m;
        label(
            &mut self.hdr_startup,
            t,
            "Startup",
            (m, 8, w, 20),
            &self.font_bold,
            nwg::HTextAlign::Left,
        )?;
        check(
            &mut self.chk_autostart,
            t,
            "Start with Windows (hidden in the tray)",
            (m, 30, w, 24),
            false,
        )?;
        label(
            &mut self.hdr_sleep,
            t,
            "Sleep",
            (m, 62, w, 20),
            &self.font_bold,
            nwg::HTextAlign::Left,
        )?;
        check(
            &mut self.chk_awake_alarms,
            t,
            "Keep the PC awake while an alarm is armed",
            (m, 84, w, 24),
            s.awake_alarms,
        )?;
        check(
            &mut self.chk_awake_timers,
            t,
            "Keep the PC awake while a timer or stopwatch is running",
            (m, 110, w, 24),
            s.awake_timers,
        )?;
        label(
            &mut self.hdr_window,
            t,
            "Window",
            (m, 144, w, 20),
            &self.font_bold,
            nwg::HTextAlign::Left,
        )?;
        check(
            &mut self.chk_tray,
            t,
            "Close and minimize hide the app to the tray",
            (m, 166, w, 24),
            s.close_to_tray,
        )?;
        label(
            &mut self.hdr_alarm,
            t,
            "Alarm",
            (m, 200, w, 20),
            &self.font_bold,
            nwg::HTextAlign::Left,
        )?;
        label(
            &mut self.lbl_snooze,
            t,
            "Snooze for",
            (m, 224, 84, 26),
            &self.font_normal,
            nwg::HTextAlign::Left,
        )?;
        let choices: Vec<String> = SNOOZE_CHOICES.iter().map(|v| v.to_string()).collect();
        let selected = SNOOZE_CHOICES
            .iter()
            .position(|v| *v == s.snooze_minutes)
            .or(Some(2));
        nwg::ComboBox::builder()
            .collection(choices)
            .selected_index(selected)
            .position((px(m + 88), px(224)))
            .size((px(70), px(200)))
            .parent(t)
            .build(&mut self.cb_snooze)?;
        label(
            &mut self.lbl_minutes,
            t,
            "minutes",
            (m + 166, 224, 80, 26),
            &self.font_normal,
            nwg::HTextAlign::Left,
        )?;
        button(
            &mut self.btn_exit,
            t,
            "Exit application",
            (m, 268, 170, 34),
            None,
        )?;
        let info = format!(
            "Data file: {}\r\nSleep prevention blocks idle sleep only. Closing the lid or choosing Sleep still sleeps the PC.",
            storage::data_file().display()
        );
        label(
            &mut self.lbl_info,
            t,
            &info,
            (m, 314, w, 62),
            &self.font_normal,
            nwg::HTextAlign::Left,
        )?;
        Ok(())
    }

    fn build_tray(&mut self) -> Result<(), nwg::NwgError> {
        nwg::TrayNotification::builder()
            .parent(&self.window)
            .icon(Some(&self.tray_icon))
            .tip(Some(WINDOW_TITLE))
            .build(&mut self.tray)?;
        nwg::Menu::builder()
            .popup(true)
            .parent(&self.window)
            .build(&mut self.tray_menu)?;
        nwg::MenuItem::builder()
            .text("Open")
            .parent(&self.tray_menu)
            .build(&mut self.mi_open)?;
        nwg::MenuItem::builder()
            .text("Stop ringing")
            .parent(&self.tray_menu)
            .build(&mut self.mi_stop)?;
        nwg::MenuSeparator::builder()
            .parent(&self.tray_menu)
            .build(&mut self.mi_sep)?;
        nwg::MenuItem::builder()
            .text("Exit")
            .parent(&self.tray_menu)
            .build(&mut self.mi_exit)?;
        Ok(())
    }

    fn build_ring_window(&mut self) -> Result<(), nwg::NwgError> {
        nwg::Window::builder()
            .flags(nwg::WindowFlags::WINDOW)
            .size((px(440), px(230)))
            .position((px(300), px(200)))
            .topmost(true)
            .title(RING_TITLE)
            .icon(Some(&self.icon))
            .build(&mut self.ring_win)?;
        fit_window(&self.ring_win, 440, 230);
        label(
            &mut self.ring_label,
            &self.ring_win,
            "",
            (20, 20, 400, 100),
            &self.font_ring,
            nwg::HTextAlign::Center,
        )?;
        button(
            &mut self.ring_snooze,
            &self.ring_win,
            "Snooze",
            (20, 140, 192, 46),
            None,
        )?;
        button(
            &mut self.ring_dismiss,
            &self.ring_win,
            "Dismiss",
            (228, 140, 192, 46),
            Some(&self.font_bold),
        )?;
        Ok(())
    }

    fn apply_initial_values(&self) {
        let now = clock::now_local();
        self.date.set_value(Some(nwg::DatePickerValue {
            year: now.date.year as u16,
            month: now.date.month as u16,
            day: now.date.day as u16,
        }));
        let next_hour = (now.hour + 1) % 24;
        self.cb_hour.set_selection(Some(next_hour as usize));
        self.cb_minute.set_selection(Some(0));
        set_check(&self.chk_autostart, autostart::is_enabled());
        self.sync_weekday_boxes();
    }

    fn selected_date(&self) -> Option<clock::Date> {
        self.date
            .value()
            .map(|v| clock::Date::new(v.year as i32, v.month as u32, v.day as u32))
    }

    fn sync_weekday_boxes(&self) {
        let weekly = Repeat::from_index(self.cb_repeat.selection().unwrap_or(0)) == Repeat::Weekly;
        if weekly && !self.day_checks.iter().any(checked) {
            if let Some(d) = self.selected_date() {
                let wd = clock::weekday_from_days(d.days()) as usize;
                set_check(&self.day_checks[wd], true);
            }
        }
        for c in self.day_checks.iter() {
            c.set_enabled(weekly);
        }
    }

    fn weekday_mask(&self) -> u8 {
        let mut mask = 0u8;
        for (i, c) in self.day_checks.iter().enumerate() {
            if checked(c) {
                mask |= 1 << i;
            }
        }
        mask
    }

    fn save(&self) {
        let st = self.state.borrow();
        let _ = storage::save(&st.settings, &st.book);
    }

    fn set_status(&self, text: &str) {
        self.lbl_status.set_text(text);
    }

    fn refresh_status(&self) {
        let now = clock::now_secs();
        let text = {
            let st = self.state.borrow();
            match st.book.next_event() {
                Some((t, label)) => {
                    let mut s = format!("{}  (in {})", clock::format_secs(t), fmt_until(t - now));
                    if !label.is_empty() {
                        let short: String = label.chars().take(34).collect();
                        s.push_str("\r\n");
                        s.push_str(&short);
                    }
                    s
                }
                None => "No active alarms".to_string(),
            }
        };
        let changed = {
            let mut st = self.state.borrow_mut();
            if st.last_next != text {
                st.last_next = text.clone();
                true
            } else {
                false
            }
        };
        if changed {
            self.lbl_next.set_text(&text);
        }
    }

    fn refresh_clock(&self) {
        let now = clock::now_local();
        let clock_text = format!("{:02}:{:02}:{:02}", now.hour, now.minute, now.second);
        let date_text = clock::format_long_date(now.date);
        let (clock_changed, date_changed) = {
            let mut st = self.state.borrow_mut();
            let c = st.last_clock != clock_text;
            if c {
                st.last_clock = clock_text.clone();
            }
            let d = st.last_date != date_text;
            if d {
                st.last_date = date_text.clone();
            }
            (c, d)
        };
        if clock_changed {
            self.lbl_clock.set_text(&clock_text);
        }
        if date_changed {
            self.lbl_date.set_text(&date_text);
        }
    }

    fn refresh_alarm_list(&self) {
        let rows: Vec<[String; 5]> = self
            .state
            .borrow()
            .book
            .alarms
            .iter()
            .map(alarm_row)
            .collect();
        let selected = self.alarm_list.selected_item();
        self.alarm_list.set_redraw(false);
        self.alarm_list.clear();
        for row in &rows {
            self.alarm_list.insert_items_row(None, row);
        }
        if let Some(i) = selected {
            if i < rows.len() {
                self.alarm_list.select_item(i, true);
            }
        }
        self.alarm_list.set_redraw(true);
    }

    fn after_alarm_change(&self) {
        self.save();
        self.refresh_alarm_list();
        self.refresh_status();
        self.set_status(ALARM_HINT);
        self.update_tip();
        self.update_awake();
    }

    fn update_tip(&self) {
        let tip = {
            let st = self.state.borrow();
            match st.book.next_event() {
                Some((t, label)) => {
                    let mut s = format!("{} - next: {}", WINDOW_TITLE, clock::format_secs(t));
                    if !label.is_empty() {
                        s.push(' ');
                        s.push_str(&label);
                    }
                    s
                }
                None => format!("{} - no active alarms", WINDOW_TITLE),
            }
        };
        let tip: String = tip.chars().take(120).collect();
        let changed = {
            let mut st = self.state.borrow_mut();
            if st.last_tip != tip {
                st.last_tip = tip.clone();
                true
            } else {
                false
            }
        };
        if changed {
            self.tray.set_tip(&tip);
        }
    }

    fn update_awake(&self) {
        let (want, changed) = {
            let mut st = self.state.borrow_mut();
            let want = (st.settings.awake_alarms && st.book.has_armed())
                || (st.settings.awake_timers
                    && (st.countdown.is_running() || st.stopwatch.is_running()))
                || !st.ringing.is_empty();
            let changed = st.awake_on != want;
            st.awake_on = want;
            (want, changed)
        };
        if changed {
            power::set_keep_awake(want);
        }
    }

    fn sync_fast_timer(&self) {
        let want = self.window.visible() && {
            let st = self.state.borrow();
            st.countdown.is_running() || st.stopwatch.is_running()
        };
        if want != self.fast_on.get() {
            if want {
                self.timer_fast.start();
            } else {
                self.timer_fast.stop();
            }
            self.fast_on.set(want);
        }
    }

    fn show_main(&self) {
        if let Some(h) = self.window.handle.hwnd() {
            unsafe {
                ShowWindow(h, SW_RESTORE);
                SetForegroundWindow(h);
            }
        }
        self.refresh_clock();
        self.refresh_status();
        self.refresh_timer_ui();
        self.refresh_stopwatch_ui();
        self.sync_fast_timer();
    }

    fn hide_main(&self) {
        self.window.set_visible(false);
        self.sync_fast_timer();
    }

    fn exit_app(&self) {
        sound::stop();
        power::set_keep_awake(false);
        self.tray.set_visibility(false);
        self.save();
        nwg::stop_thread_dispatch();
    }

    fn tick(&self) {
        let now_secs = clock::now_secs();
        let now = Instant::now();
        let mut texts: Vec<String> = Vec::new();
        let alarms_fired;
        {
            let mut st = self.state.borrow_mut();
            let rings: Vec<Ring> = st.book.tick(now_secs);
            alarms_fired = !rings.is_empty();
            texts.extend(rings.into_iter().map(|r| r.text));
            if st.countdown.poll_finished(now) {
                texts.push("Timer finished".to_string());
            }
        }
        if alarms_fired {
            self.after_alarm_change();
        }
        if !texts.is_empty() {
            self.refresh_timer_ui();
            self.ring(texts);
        }
        if self.window.visible() {
            self.refresh_clock();
            self.refresh_status();
            self.refresh_live_displays();
        }
        self.update_tip();
        self.update_awake();
        self.sync_fast_timer();
    }

    fn refresh_live_displays(&self) {
        let now = Instant::now();
        let (timer_text, sw_text, timer_active) = {
            let st = self.state.borrow();
            let timer_active = !st.countdown.is_idle();
            let timer_text = if timer_active {
                Some(fmt_countdown(st.countdown.remaining_ms(now)))
            } else {
                None
            };
            let sw_text = fmt_stopwatch(st.stopwatch.elapsed_ms(now));
            (timer_text, sw_text, timer_active)
        };
        if timer_active {
            if let Some(text) = timer_text {
                let changed = {
                    let mut st = self.state.borrow_mut();
                    if st.last_timer_text != text {
                        st.last_timer_text = text.clone();
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    self.lbl_timer.set_text(&text);
                }
            }
        }
        let sw_changed = {
            let mut st = self.state.borrow_mut();
            if st.last_sw_text != sw_text {
                st.last_sw_text = sw_text.clone();
                true
            } else {
                false
            }
        };
        if sw_changed {
            self.lbl_sw.set_text(&sw_text);
        }
    }

    fn ring(&self, texts: Vec<String>) {
        let first = {
            let mut st = self.state.borrow_mut();
            let first = st.ringing.is_empty();
            st.ringing.extend(texts.iter().cloned());
            first
        };
        self.update_ring_window_text();
        if first {
            power::wake_display();
        }
        if let Some(h) = self.ring_win.handle.hwnd() {
            unsafe {
                ShowWindow(h, SW_SHOW);
                SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
                SetForegroundWindow(h);
            }
        }
        sound::start_loop();
        self.tray.show(
            &texts.join("; "),
            Some(RING_TITLE),
            Some(nwg::TrayNotificationFlags::INFO_ICON | nwg::TrayNotificationFlags::SILENT),
            None,
        );
        self.update_awake();
    }

    fn update_ring_window_text(&self) {
        let (text, minutes) = {
            let st = self.state.borrow();
            (st.ringing.join("\r\n"), st.settings.snooze_minutes)
        };
        self.ring_label.set_text(&text);
        self.ring_snooze
            .set_text(&format!("Snooze {} min", minutes));
    }

    fn dismiss_ring(&self) {
        {
            let mut st = self.state.borrow_mut();
            st.ringing.clear();
        }
        sound::stop();
        self.ring_win.set_visible(false);
        self.update_awake();
    }

    fn snooze_ring(&self) {
        let now = clock::now_secs();
        {
            let mut st = self.state.borrow_mut();
            let at = now + st.settings.snooze_minutes as i64 * 60;
            let items = std::mem::take(&mut st.ringing);
            for text in items {
                st.book.snooze(text, at);
            }
        }
        sound::stop();
        self.ring_win.set_visible(false);
        self.refresh_status();
        self.update_tip();
        self.update_awake();
    }

    fn on_add(&self) {
        let date = match self.selected_date() {
            Some(d) => d,
            None => {
                self.set_status("Pick a date first");
                return;
            }
        };
        let hour = self.cb_hour.selection().unwrap_or(0) as u32;
        let minute = self.cb_minute.selection().unwrap_or(0) as u32;
        let repeat = Repeat::from_index(self.cb_repeat.selection().unwrap_or(0));
        let mask = self.weekday_mask();
        let label = self.in_label.text();
        let now = clock::now_secs();
        let result = self
            .state
            .borrow_mut()
            .book
            .add(&label, date, hour, minute, repeat, mask, now);
        match result {
            Ok(_) => {
                self.in_label.set_text("");
                self.after_alarm_change();
            }
            Err(msg) => self.set_status(&msg),
        }
    }

    fn on_toggle(&self) {
        let index = match self.alarm_list.selected_item() {
            Some(i) => i,
            None => {
                self.set_status("Select an alarm in the list first");
                return;
            }
        };
        let now = clock::now_secs();
        let result = self.state.borrow_mut().book.toggle(index, now);
        match result {
            Ok(_) => {
                self.after_alarm_change();
            }
            Err(msg) => self.set_status(&msg),
        }
    }

    fn on_delete(&self) {
        let index = match self.alarm_list.selected_item() {
            Some(i) => i,
            None => {
                self.set_status("Select an alarm in the list first");
                return;
            }
        };
        self.state.borrow_mut().book.remove(index);
        self.after_alarm_change();
    }

    fn read_number(input: &nwg::TextInput) -> u64 {
        input.text().trim().parse::<u64>().unwrap_or(0)
    }

    fn timer_input_secs(&self) -> u64 {
        let h = App::read_number(&self.in_th).min(999);
        let m = App::read_number(&self.in_tm).min(999);
        let s = App::read_number(&self.in_ts).min(999);
        h * 3600 + m * 60 + s
    }

    fn refresh_timer_ui(&self) {
        let now = Instant::now();
        let (idle, running, remaining_ms) = {
            let st = self.state.borrow();
            (
                st.countdown.is_idle(),
                st.countdown.is_running(),
                st.countdown.remaining_ms(now),
            )
        };
        let text = if idle {
            fmt_countdown(self.timer_input_secs() * 1000)
        } else {
            fmt_countdown(remaining_ms)
        };
        self.state.borrow_mut().last_timer_text = text.clone();
        self.lbl_timer.set_text(&text);
        let button = if running {
            "Pause"
        } else if idle {
            "Start"
        } else {
            "Resume"
        };
        self.btn_timer_start.set_text(button);
        self.in_th.set_enabled(idle);
        self.in_tm.set_enabled(idle);
        self.in_ts.set_enabled(idle);
        self.lbl_timer_hint.set_text(if idle {
            TIMER_IDLE_HINT
        } else if running {
            "Running"
        } else {
            "Paused"
        });
    }

    fn on_timer_start(&self) {
        let now = Instant::now();
        let input_secs = self.timer_input_secs();
        let mut rejected = false;
        {
            let mut st = self.state.borrow_mut();
            if st.countdown.is_running() {
                st.countdown.pause(now);
            } else {
                if st.countdown.is_idle() {
                    if input_secs == 0 {
                        rejected = true;
                    } else {
                        st.countdown.set_total_secs(input_secs);
                    }
                }
                if !rejected {
                    st.countdown.start(now);
                }
            }
        }
        if rejected {
            self.lbl_timer_hint
                .set_text("Enter a duration greater than zero");
            return;
        }
        self.refresh_timer_ui();
        self.update_awake();
        self.sync_fast_timer();
    }

    fn on_preset(&self, index: usize) {
        if !self.state.borrow().countdown.is_idle() {
            return;
        }
        let secs = PRESET_SECS.get(index).copied().unwrap_or(0);
        self.in_th.set_text(&(secs / 3600).to_string());
        self.in_tm.set_text(&((secs % 3600) / 60).to_string());
        self.in_ts.set_text(&(secs % 60).to_string());
        self.refresh_timer_ui();
    }

    fn on_timer_reset(&self) {
        self.state.borrow_mut().countdown.reset();
        self.refresh_timer_ui();
        self.update_awake();
        self.sync_fast_timer();
    }

    fn refresh_stopwatch_ui(&self) {
        let now = Instant::now();
        let (running, ms) = {
            let st = self.state.borrow();
            (st.stopwatch.is_running(), st.stopwatch.elapsed_ms(now))
        };
        let text = fmt_stopwatch(ms);
        self.state.borrow_mut().last_sw_text = text.clone();
        self.lbl_sw.set_text(&text);
        self.btn_sw_start.set_text(if running {
            "Pause"
        } else if ms > 0 {
            "Resume"
        } else {
            "Start"
        });
    }

    fn on_sw_start(&self) {
        let now = Instant::now();
        {
            let mut st = self.state.borrow_mut();
            if st.stopwatch.is_running() {
                st.stopwatch.pause(now);
            } else {
                st.stopwatch.start(now);
            }
        }
        self.refresh_stopwatch_ui();
        self.update_awake();
        self.sync_fast_timer();
    }

    fn on_sw_lap(&self) {
        let lap = self.state.borrow_mut().stopwatch.lap(Instant::now());
        if let Some(l) = lap {
            let row = [
                l.number.to_string(),
                fmt_stopwatch(l.lap_ms),
                fmt_stopwatch(l.total_ms),
            ];
            self.sw_laps.insert_items_row(Some(0), &row);
        }
    }

    fn on_sw_reset(&self) {
        self.state.borrow_mut().stopwatch.reset();
        self.sw_laps.clear();
        self.refresh_stopwatch_ui();
        self.update_awake();
        self.sync_fast_timer();
    }

    fn on_settings_changed(&self) {
        {
            let mut st = self.state.borrow_mut();
            st.settings.awake_alarms = checked(&self.chk_awake_alarms);
            st.settings.awake_timers = checked(&self.chk_awake_timers);
            st.settings.close_to_tray = checked(&self.chk_tray);
            if let Some(i) = self.cb_snooze.selection() {
                if let Some(m) = SNOOZE_CHOICES.get(i) {
                    st.settings.snooze_minutes = *m;
                }
            }
        }
        self.save();
        self.update_awake();
        self.update_ring_window_text();
    }

    fn on_autostart_changed(&self) {
        let want = checked(&self.chk_autostart);
        if let Err(e) = autostart::set_enabled(want) {
            set_check(&self.chk_autostart, !want);
            nwg::modal_error_message(
                &self.window,
                WINDOW_TITLE,
                &format!("Could not change the startup setting: {}", e),
            );
        }
    }

    fn show_tray_menu(&self) {
        let (x, y) = nwg::GlobalCursor::position();
        self.tray_menu.popup(x, y);
    }

    fn on_event(&self, evt: nwg::Event, data: &nwg::EventData, handle: nwg::ControlHandle) {
        use nwg::Event as E;
        match evt {
            E::OnButtonClick => {
                if handle == self.btn_add.handle {
                    self.on_add();
                } else if handle == self.btn_toggle.handle {
                    self.on_toggle();
                } else if handle == self.btn_delete.handle {
                    self.on_delete();
                } else if handle == self.btn_timer_start.handle {
                    self.on_timer_start();
                } else if handle == self.btn_timer_reset.handle {
                    self.on_timer_reset();
                } else if handle == self.btn_sw_start.handle {
                    self.on_sw_start();
                } else if handle == self.btn_sw_lap.handle {
                    self.on_sw_lap();
                } else if handle == self.btn_sw_reset.handle {
                    self.on_sw_reset();
                } else if let Some(i) = self.presets.iter().position(|b| handle == b.handle) {
                    self.on_preset(i);
                } else if handle == self.btn_exit.handle {
                    self.exit_app();
                } else if handle == self.chk_autostart.handle {
                    self.on_autostart_changed();
                } else if handle == self.chk_awake_alarms.handle
                    || handle == self.chk_awake_timers.handle
                    || handle == self.chk_tray.handle
                {
                    self.on_settings_changed();
                }
            }
            E::OnListViewItemActivated => {
                if handle == self.alarm_list.handle {
                    self.on_toggle();
                }
            }
            E::OnComboxBoxSelection => {
                if handle == self.cb_repeat.handle {
                    self.sync_weekday_boxes();
                } else if handle == self.cb_snooze.handle {
                    self.on_settings_changed();
                }
            }
            E::OnTextInput => {
                if handle == self.in_th.handle
                    || handle == self.in_tm.handle
                    || handle == self.in_ts.handle
                {
                    if self.state.borrow().countdown.is_idle() {
                        self.refresh_timer_ui();
                    }
                }
            }
            E::OnTimerTick => {
                if handle == self.timer_slow.handle || handle == self.timer_fast.handle {
                    self.tick();
                }
            }
            E::OnWindowClose => {
                if handle == self.window.handle {
                    let to_tray = self.state.borrow().settings.close_to_tray;
                    if to_tray {
                        if let nwg::EventData::OnWindowClose(c) = data {
                            c.close(false);
                        }
                        self.hide_main();
                    } else {
                        self.exit_app();
                    }
                }
            }
            E::OnWindowMinimize => {
                if handle == self.window.handle && self.state.borrow().settings.close_to_tray {
                    self.hide_main();
                }
            }
            E::OnMousePress(nwg::MousePressEvent::MousePressLeftUp) => {
                if handle == self.tray.handle {
                    self.show_main();
                }
            }
            E::OnContextMenu => {
                if handle == self.tray.handle {
                    self.show_tray_menu();
                }
            }
            E::OnMenuItemSelected => {
                if handle == self.mi_open.handle {
                    self.show_main();
                } else if handle == self.mi_stop.handle {
                    self.dismiss_ring();
                } else if handle == self.mi_exit.handle {
                    self.exit_app();
                }
            }
            _ => {}
        }
    }

    fn on_ring_event(&self, evt: nwg::Event, data: &nwg::EventData, handle: nwg::ControlHandle) {
        match evt {
            nwg::Event::OnButtonClick => {
                if handle == self.ring_snooze.handle {
                    self.snooze_ring();
                } else if handle == self.ring_dismiss.handle {
                    self.dismiss_ring();
                }
            }
            nwg::Event::OnWindowClose => {
                if handle == self.ring_win.handle {
                    if let nwg::EventData::OnWindowClose(c) = data {
                        c.close(false);
                    }
                    self.dismiss_ring();
                }
            }
            _ => {}
        }
    }
}

pub fn run() {
    let start_hidden = std::env::args().any(|a| a == autostart::MINIMIZED_ARG);
    if !instance::acquire(WINDOW_TITLE) {
        return;
    }
    unsafe {
        SetProcessDPIAware();
    }
    let _ = SCALE.set(detect_scale());
    if nwg::init().is_err() {
        return;
    }
    autostart::refresh_path();

    let app = match App::build(start_hidden) {
        Ok(a) => a,
        Err(e) => {
            nwg::modal_error_message(
                nwg::ControlHandle::NoHandle,
                WINDOW_TITLE,
                &format!("Failed to start: {}", e),
            );
            return;
        }
    };

    let main_ui = Rc::clone(&app);
    let main_handler =
        nwg::full_bind_event_handler(&app.window.handle, move |evt, data, handle| {
            main_ui.on_event(evt, &data, handle);
        });
    let ring_ui = Rc::clone(&app);
    let ring_handler =
        nwg::full_bind_event_handler(&app.ring_win.handle, move |evt, data, handle| {
            ring_ui.on_ring_event(evt, &data, handle);
        });
    let show_ui = Rc::clone(&app);
    let raw_handler = nwg::bind_raw_event_handler(
        &app.window.handle,
        RAW_HANDLER_ID,
        move |_hwnd, msg, _w, _l| {
            if msg == instance::MSG_SHOW {
                show_ui.show_main();
            }
            None
        },
    );

    nwg::dispatch_thread_events();

    nwg::unbind_event_handler(&main_handler);
    nwg::unbind_event_handler(&ring_handler);
    if let Ok(h) = raw_handler {
        let _ = nwg::unbind_raw_event_handler(&h);
    }
}
