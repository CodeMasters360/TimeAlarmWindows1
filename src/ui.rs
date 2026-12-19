#![allow(deprecated)]

use crate::autostart;
use crate::clock;
use crate::instance;
use crate::model::{
    fmt_countdown, fmt_stopwatch, AlarmBook, Countdown, Repeat, Ring, Settings, Stopwatch,
    SNOOZE_CHOICES,
};
use crate::power;
use crate::sound;
use crate::storage;
use native_windows_gui as nwg;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;
use winapi::um::winuser::{
    GetSystemMetrics, SetForegroundWindow, SetProcessDPIAware, SetWindowPos, ShowWindow,
    HWND_TOPMOST, SM_CXSMICON, SWP_NOMOVE, SWP_NOSIZE, SW_RESTORE, SW_SHOW,
};

pub const WINDOW_TITLE: &str = "Alarm Clock";
const RING_TITLE: &str = "Alarm!";
const RAW_HANDLER_ID: usize = 0x10001;
const TIMER_TEXT_IDLE_HINT: &str = "Set a duration and press Start";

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
        }
    }
}

#[derive(Default)]
struct App {
    state: RefCell<State>,
    fast_on: Cell<bool>,

    icon: nwg::Icon,
    tray_icon: nwg::Icon,
    font_big: nwg::Font,
    font_medium: nwg::Font,

    window: nwg::Window,
    tabs: nwg::TabsContainer,
    tab_alarm: nwg::Tab,
    tab_timer: nwg::Tab,
    tab_stopwatch: nwg::Tab,
    tab_settings: nwg::Tab,

    alarm_list: nwg::ListBox<String>,
    lbl_label: nwg::Label,
    in_label: nwg::TextInput,
    lbl_date: nwg::Label,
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
    sw_laps: nwg::ListBox<String>,

    chk_autostart: nwg::CheckBox,
    chk_awake_alarms: nwg::CheckBox,
    chk_awake_timers: nwg::CheckBox,
    chk_tray: nwg::CheckBox,
    lbl_snooze: nwg::Label,
    cb_snooze: nwg::ComboBox<String>,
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

fn make_label<P: Into<nwg::ControlHandle>>(
    out: &mut nwg::Label,
    parent: P,
    text: &str,
    pos: (i32, i32),
    size: (i32, i32),
) -> Result<(), nwg::NwgError> {
    nwg::Label::builder()
        .text(text)
        .position(pos)
        .size(size)
        .parent(parent)
        .build(out)
}

fn make_button<P: Into<nwg::ControlHandle>>(
    out: &mut nwg::Button,
    parent: P,
    text: &str,
    pos: (i32, i32),
    size: (i32, i32),
) -> Result<(), nwg::NwgError> {
    nwg::Button::builder()
        .text(text)
        .position(pos)
        .size(size)
        .parent(parent)
        .build(out)
}

fn make_check<P: Into<nwg::ControlHandle>>(
    out: &mut nwg::CheckBox,
    parent: P,
    text: &str,
    pos: (i32, i32),
    size: (i32, i32),
    checked: bool,
) -> Result<(), nwg::NwgError> {
    let state = if checked {
        nwg::CheckBoxState::Checked
    } else {
        nwg::CheckBoxState::Unchecked
    };
    nwg::CheckBox::builder()
        .text(text)
        .position(pos)
        .size(size)
        .check_state(state)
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

impl App {
    fn build(start_hidden: bool) -> Result<Rc<App>, nwg::NwgError> {
        let mut app = App::default();
        let data = storage::load();
        {
            let mut st = app.state.borrow_mut();
            st.settings = data.settings;
            st.book = data.book;
        }

        nwg::Font::set_global_family("Segoe UI")?;
        nwg::Font::builder()
            .family("Segoe UI")
            .size(46)
            .weight(600)
            .build(&mut app.font_big)?;
        nwg::Font::builder()
            .family("Segoe UI")
            .size(22)
            .weight(500)
            .build(&mut app.font_medium)?;

        app.icon = load_icon(None);
        let small = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
        app.tray_icon = load_icon(Some((small, small)));

        nwg::Window::builder()
            .flags(nwg::WindowFlags::WINDOW | nwg::WindowFlags::MINIMIZE_BOX)
            .size((540, 520))
            .position((300, 200))
            .center(true)
            .title(WINDOW_TITLE)
            .icon(Some(&app.icon))
            .build(&mut app.window)?;

        nwg::TabsContainer::builder()
            .parent(&app.window)
            .position((8, 8))
            .size((516, 468))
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

        app.build_alarm_tab()?;
        app.build_timer_tab()?;
        app.build_stopwatch_tab()?;
        app.build_settings_tab()?;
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
        app.refresh_status();
        app.refresh_timer_ui();
        app.refresh_stopwatch_ui();
        app.update_awake();
        app.update_tip();

        if !start_hidden {
            app.show_main();
        }
        Ok(app)
    }

    fn build_alarm_tab(&mut self) -> Result<(), nwg::NwgError> {
        let t = &self.tab_alarm;
        nwg::ListBox::builder()
            .collection(Vec::<String>::new())
            .position((8, 8))
            .size((484, 150))
            .parent(t)
            .build(&mut self.alarm_list)?;

        make_label(&mut self.lbl_label, t, "Label", (8, 174), (60, 22))?;
        nwg::TextInput::builder()
            .position((70, 170))
            .size((420, 24))
            .parent(t)
            .build(&mut self.in_label)?;

        make_label(&mut self.lbl_date, t, "Date", (8, 208), (60, 22))?;
        nwg::DatePicker::builder()
            .position((70, 204))
            .size((130, 24))
            .format(Some("yyyy-MM-dd"))
            .parent(t)
            .build(&mut self.date)?;

        make_label(&mut self.lbl_time, t, "Time", (222, 208), (40, 22))?;
        nwg::ComboBox::builder()
            .collection(two_digit_list(24))
            .selected_index(Some(0))
            .position((264, 204))
            .size((56, 200))
            .parent(t)
            .build(&mut self.cb_hour)?;
        make_label(&mut self.lbl_colon, t, ":", (324, 208), (8, 22))?;
        nwg::ComboBox::builder()
            .collection(two_digit_list(60))
            .selected_index(Some(0))
            .position((336, 204))
            .size((56, 200))
            .parent(t)
            .build(&mut self.cb_minute)?;

        make_label(&mut self.lbl_repeat, t, "Repeat", (8, 244), (60, 22))?;
        let names: Vec<String> = Repeat::ALL
            .iter()
            .map(|r| r.menu_name().to_string())
            .collect();
        nwg::ComboBox::builder()
            .collection(names)
            .selected_index(Some(0))
            .position((70, 240))
            .size((170, 200))
            .parent(t)
            .build(&mut self.cb_repeat)?;

        let day_names = crate::clock::WEEKDAY_NAMES;
        for (i, check) in self.day_checks.iter_mut().enumerate() {
            make_check(
                check,
                t,
                day_names[i],
                (8 + (i as i32) * 68, 276),
                (64, 22),
                false,
            )?;
        }

        make_button(&mut self.btn_add, t, "Add alarm", (8, 312), (150, 30))?;
        make_button(
            &mut self.btn_toggle,
            t,
            "Enable / Disable",
            (168, 312),
            (150, 30),
        )?;
        make_button(&mut self.btn_delete, t, "Delete", (328, 312), (150, 30))?;
        make_label(&mut self.lbl_status, t, "", (8, 356), (484, 60))?;
        Ok(())
    }

    fn build_timer_tab(&mut self) -> Result<(), nwg::NwgError> {
        let t = &self.tab_timer;
        nwg::Label::builder()
            .text("00:00:00")
            .font(Some(&self.font_big))
            .h_align(nwg::HTextAlign::Center)
            .position((8, 24))
            .size((484, 80))
            .parent(t)
            .build(&mut self.lbl_timer)?;

        make_label(&mut self.lbl_th, t, "Hours", (100, 130), (80, 20))?;
        make_label(&mut self.lbl_tm, t, "Minutes", (210, 130), (80, 20))?;
        make_label(&mut self.lbl_ts, t, "Seconds", (320, 130), (80, 20))?;
        let inputs: [(&mut nwg::TextInput, &str, i32); 3] = [
            (&mut self.in_th, "0", 100),
            (&mut self.in_tm, "5", 210),
            (&mut self.in_ts, "0", 320),
        ];
        for (input, text, x) in inputs {
            nwg::TextInput::builder()
                .text(text)
                .limit(3)
                .flags(
                    nwg::TextInputFlags::VISIBLE
                        | nwg::TextInputFlags::NUMBER
                        | nwg::TextInputFlags::TAB_STOP,
                )
                .align(nwg::HTextAlign::Center)
                .position((x, 154))
                .size((80, 28))
                .parent(t)
                .build(input)?;
        }

        make_button(&mut self.btn_timer_start, t, "Start", (100, 210), (140, 36))?;
        make_button(&mut self.btn_timer_reset, t, "Reset", (260, 210), (140, 36))?;
        nwg::Label::builder()
            .text(TIMER_TEXT_IDLE_HINT)
            .h_align(nwg::HTextAlign::Center)
            .position((8, 262))
            .size((484, 24))
            .parent(t)
            .build(&mut self.lbl_timer_hint)?;
        Ok(())
    }

    fn build_stopwatch_tab(&mut self) -> Result<(), nwg::NwgError> {
        let t = &self.tab_stopwatch;
        nwg::Label::builder()
            .text("00:00:00.00")
            .font(Some(&self.font_big))
            .h_align(nwg::HTextAlign::Center)
            .position((8, 24))
            .size((484, 80))
            .parent(t)
            .build(&mut self.lbl_sw)?;
        make_button(&mut self.btn_sw_start, t, "Start", (50, 118), (130, 36))?;
        make_button(&mut self.btn_sw_lap, t, "Lap", (190, 118), (130, 36))?;
        make_button(&mut self.btn_sw_reset, t, "Reset", (330, 118), (130, 36))?;
        nwg::ListBox::builder()
            .collection(Vec::<String>::new())
            .position((8, 170))
            .size((484, 250))
            .parent(t)
            .build(&mut self.sw_laps)?;
        Ok(())
    }

    fn build_settings_tab(&mut self) -> Result<(), nwg::NwgError> {
        let t = &self.tab_settings;
        let s = self.state.borrow().settings.clone();
        make_check(
            &mut self.chk_autostart,
            t,
            "Start with Windows (starts hidden in the tray)",
            (12, 16),
            (480, 24),
            false,
        )?;
        make_check(
            &mut self.chk_awake_alarms,
            t,
            "Prevent sleep while an alarm is armed",
            (12, 50),
            (480, 24),
            s.awake_alarms,
        )?;
        make_check(
            &mut self.chk_awake_timers,
            t,
            "Prevent sleep while a timer or stopwatch is running",
            (12, 84),
            (480, 24),
            s.awake_timers,
        )?;
        make_check(
            &mut self.chk_tray,
            t,
            "Close and minimize buttons hide the app to the tray",
            (12, 118),
            (480, 24),
            s.close_to_tray,
        )?;
        make_label(
            &mut self.lbl_snooze,
            t,
            "Snooze (minutes)",
            (12, 160),
            (130, 22),
        )?;
        let choices: Vec<String> = SNOOZE_CHOICES.iter().map(|m| m.to_string()).collect();
        let selected = SNOOZE_CHOICES
            .iter()
            .position(|m| *m == s.snooze_minutes)
            .or(Some(2));
        nwg::ComboBox::builder()
            .collection(choices)
            .selected_index(selected)
            .position((150, 156))
            .size((80, 200))
            .parent(t)
            .build(&mut self.cb_snooze)?;
        make_button(
            &mut self.btn_exit,
            t,
            "Exit application",
            (12, 206),
            (160, 34),
        )?;
        let info = format!(
            "Data file: {}\r\nSleep prevention stops idle sleep only. Closing the lid or choosing Sleep still sleeps the PC.",
            storage::data_file().display()
        );
        make_label(&mut self.lbl_info, t, &info, (12, 262), (480, 80))?;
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
            .size((440, 230))
            .position((400, 300))
            .center(true)
            .topmost(true)
            .title(RING_TITLE)
            .icon(Some(&self.icon))
            .build(&mut self.ring_win)?;
        nwg::Label::builder()
            .text("")
            .font(Some(&self.font_medium))
            .h_align(nwg::HTextAlign::Center)
            .position((16, 16))
            .size((400, 110))
            .parent(&self.ring_win)
            .build(&mut self.ring_label)?;
        make_button(
            &mut self.ring_snooze,
            &self.ring_win,
            "Snooze",
            (16, 140),
            (190, 42),
        )?;
        make_button(
            &mut self.ring_dismiss,
            &self.ring_win,
            "Dismiss",
            (222, 140),
            (190, 42),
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
        let text = {
            let st = self.state.borrow();
            match st.book.next_event() {
                Some((t, label)) => {
                    let mut s = format!("Next alarm: {}", clock::format_secs(t));
                    if !label.is_empty() {
                        s.push_str("   ");
                        s.push_str(&label);
                    }
                    s.push_str("\r\nRepeating alarms start on the selected date.");
                    s
                }
                None => {
                    "No active alarms.\r\nRepeating alarms start on the selected date.".to_string()
                }
            }
        };
        self.lbl_status.set_text(&text);
    }

    fn refresh_alarm_list(&self) {
        let items: Vec<String> = self
            .state
            .borrow()
            .book
            .alarms
            .iter()
            .map(|a| a.summary())
            .collect();
        let _ = self.alarm_list.set_collection(items);
    }

    fn after_alarm_change(&self) {
        self.save();
        self.refresh_alarm_list();
        self.refresh_status();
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
        let index = match self.alarm_list.selection() {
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
                self.alarm_list.set_selection(Some(index));
            }
            Err(msg) => self.set_status(&msg),
        }
    }

    fn on_delete(&self) {
        let index = match self.alarm_list.selection() {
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
            TIMER_TEXT_IDLE_HINT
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
            let line = format!(
                "Lap {:>2}   {}   (total {})",
                l.number,
                fmt_stopwatch(l.lap_ms),
                fmt_stopwatch(l.total_ms)
            );
            self.sw_laps.insert(0, line);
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
