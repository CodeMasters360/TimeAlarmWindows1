use crate::autostart;
use crate::clock::{self, Date};
use crate::instance;
use crate::model::{
    fmt_countdown, fmt_stopwatch, fmt_until, ring_arc, Alarm, AlarmBook, Countdown, Repeat,
    Settings, Stopwatch,
};
use crate::power;
use crate::sound;
use crate::storage;
use crate::winutil;
use slint::{CloseRequestResponse, ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

slint::include_modules!();

const WINDOW_TITLE: &str = "Alarm Clock";
const RING_TITLE: &str = "Alarm!";
const PRESET_SECS: [u64; 6] = [60, 300, 600, 900, 1800, 3600];

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy)]
enum TrayCmd {
    Open,
    Stop,
    Exit,
}

fn dispatch(cmd: TrayCmd) {
    let _ = slint::invoke_from_event_loop(move || {
        let app = APP.with(|cell| cell.borrow().as_ref().cloned());
        if let Some(app) = app {
            app.on_tray(cmd);
        }
    });
}

struct State {
    book: AlarmBook,
    settings: Settings,
    countdown: Countdown,
    stopwatch: Stopwatch,
    ringing: Vec<String>,
    awake_on: bool,
    last_tip: String,
    form_date: Date,
    cal_year: i32,
    cal_month: u32,
    main_visible: bool,
}

struct App {
    main: MainWindow,
    ring: RingWindow,
    state: RefCell<State>,
    alarms_model: Rc<VecModel<AlarmItem>>,
    laps_model: Rc<VecModel<LapItem>>,
    cells_model: Rc<VecModel<CalCell>>,
    tray: TrayIcon,
    engine: Timer,
    fast: Timer,
    toast_timer: Timer,
    fast_on: Cell<bool>,
}

fn fallback_icon() -> Icon {
    let n = 32u32;
    let c = n as f32 / 2.0;
    let mut rgba = vec![0u8; (n * n * 4) as usize];
    let near_segment = |x: f32, y: f32, x2: f32, y2: f32, w: f32| -> bool {
        let (dx, dy) = (x2 - c, y2 - c);
        let len2 = dx * dx + dy * dy;
        let t = (((x - c) * dx + (y - c) * dy) / len2).clamp(0.0, 1.0);
        let (px, py) = (c + t * dx, c + t * dy);
        ((x - px).powi(2) + (y - py).powi(2)).sqrt() < w
    };
    for yy in 0..n {
        for xx in 0..n {
            let (x, y) = (xx as f32 + 0.5, yy as f32 + 0.5);
            let r = ((x - c).powi(2) + (y - c).powi(2)).sqrt();
            let idx = ((yy * n + xx) * 4) as usize;
            let color: Option<[u8; 3]> = if r < c * 0.95 {
                if near_segment(x, y, c, c - 9.0, 1.4) || near_segment(x, y, c + 7.0, c + 3.0, 1.4)
                {
                    Some([35, 35, 45])
                } else if r < c * 0.78 {
                    Some([255, 255, 255])
                } else {
                    Some([47, 128, 237])
                }
            } else {
                None
            };
            if let Some(rgb) = color {
                rgba[idx..idx + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
    }
    Icon::from_rgba(rgba, n, n).expect("valid icon data")
}

fn build_tray() -> Result<TrayIcon, Box<dyn std::error::Error>> {
    let menu = Menu::new();
    let open = MenuItem::new("Open", true, None);
    let stop = MenuItem::new("Stop ringing", true, None);
    let exit = MenuItem::new("Exit", true, None);
    menu.append_items(&[&open, &stop, &PredefinedMenuItem::separator(), &exit])?;
    let (open_id, stop_id, exit_id) = (open.id().clone(), stop.id().clone(), exit.id().clone());
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if event.id == open_id {
            dispatch(TrayCmd::Open);
        } else if event.id == stop_id {
            dispatch(TrayCmd::Stop);
        } else if event.id == exit_id {
            dispatch(TrayCmd::Exit);
        }
    }));
    TrayIconEvent::set_event_handler(Some(|event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            dispatch(TrayCmd::Open);
        }
    }));
    let icon = Icon::from_resource(1, None).unwrap_or_else(|_| fallback_icon());
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip(WINDOW_TITLE)
        .with_icon(icon)
        .build()?;
    Ok(tray)
}

fn alarm_detail(a: &Alarm, now: i64) -> String {
    let when = match a.next {
        Some(n) if a.enabled => format!("Next {}", clock::format_day_word(n, now)),
        _ if a.repeat == Repeat::Once => a.date.to_text(),
        _ => "Off".to_string(),
    };
    format!("{}  ·  {}", a.repeat_text(), when)
}

macro_rules! bind0 {
    ($app:expr, $on:ident, $method:ident) => {{
        let weak = Rc::downgrade($app);
        $app.main.$on(move || {
            if let Some(a) = weak.upgrade() {
                a.$method();
            }
        });
    }};
}

macro_rules! bind1 {
    ($app:expr, $on:ident, $method:ident) => {{
        let weak = Rc::downgrade($app);
        $app.main.$on(move |v| {
            if let Some(a) = weak.upgrade() {
                a.$method(v);
            }
        });
    }};
}

impl App {
    fn new() -> Result<Rc<App>, Box<dyn std::error::Error>> {
        let data = storage::load();
        let today = clock::now_local().date;
        let app = Rc::new(App {
            main: MainWindow::new()?,
            ring: RingWindow::new()?,
            state: RefCell::new(State {
                book: data.book,
                settings: data.settings,
                countdown: Countdown::default(),
                stopwatch: Stopwatch::default(),
                ringing: Vec::new(),
                awake_on: false,
                last_tip: String::new(),
                form_date: today,
                cal_year: today.year,
                cal_month: today.month,
                main_visible: false,
            }),
            alarms_model: Rc::new(VecModel::default()),
            laps_model: Rc::new(VecModel::default()),
            cells_model: Rc::new(VecModel::default()),
            tray: build_tray()?,
            engine: Timer::default(),
            fast: Timer::default(),
            toast_timer: Timer::default(),
            fast_on: Cell::new(false),
        });
        app.wire();
        app.init_view();
        Ok(app)
    }

    fn wire(self: &Rc<Self>) {
        bind0!(self, on_open_new, open_new);
        bind0!(self, on_close_new, close_new);
        bind0!(self, on_save_alarm, save_alarm);
        bind1!(self, on_toggle_alarm, toggle_alarm);
        bind1!(self, on_delete_alarm, delete_alarm);
        bind0!(self, on_cal_prev, cal_prev);
        bind0!(self, on_cal_next, cal_next);
        bind1!(self, on_cal_pick, cal_pick);
        bind0!(self, on_cal_today, cal_today);
        bind0!(self, on_cal_tomorrow, cal_tomorrow);
        bind0!(self, on_timer_toggle, timer_toggle);
        bind0!(self, on_timer_reset, timer_reset);
        bind1!(self, on_timer_preset, timer_preset);
        bind0!(self, on_timer_edited, timer_edited);
        bind0!(self, on_sw_toggle, sw_toggle);
        bind0!(self, on_sw_lap, sw_lap);
        bind0!(self, on_sw_reset, sw_reset);
        bind1!(self, on_snooze_changed, snooze_changed);
        bind0!(self, on_exit_app, exit_app);

        let weak = Rc::downgrade(self);
        self.main.on_setting_changed(move |key, value| {
            if let Some(a) = weak.upgrade() {
                a.setting_changed(key.as_str(), value);
            }
        });

        let weak = Rc::downgrade(self);
        self.main
            .window()
            .on_close_requested(move || match weak.upgrade() {
                Some(a) => a.on_main_close(),
                None => CloseRequestResponse::HideWindow,
            });

        let weak = Rc::downgrade(self);
        self.ring.on_snooze(move || {
            if let Some(a) = weak.upgrade() {
                a.snooze_ring();
            }
        });
        let weak = Rc::downgrade(self);
        self.ring.on_dismiss(move || {
            if let Some(a) = weak.upgrade() {
                a.dismiss_ring();
            }
        });
        let weak = Rc::downgrade(self);
        self.ring.window().on_close_requested(move || {
            if let Some(a) = weak.upgrade() {
                a.dismiss_ring();
            }
            CloseRequestResponse::HideWindow
        });

        let weak = Rc::downgrade(self);
        self.engine.start(
            TimerMode::Repeated,
            Duration::from_millis(1000),
            move || {
                if let Some(a) = weak.upgrade() {
                    a.tick();
                }
            },
        );
        let weak = Rc::downgrade(self);
        self.fast
            .start(TimerMode::Repeated, Duration::from_millis(50), move || {
                if let Some(a) = weak.upgrade() {
                    a.tick();
                }
            });
        self.fast.stop();
    }

    fn init_view(&self) {
        let s = self.state.borrow().settings.clone();
        self.main
            .set_alarms(ModelRc::from(self.alarms_model.clone()));
        self.main.set_laps(ModelRc::from(self.laps_model.clone()));
        self.main
            .set_cal_cells(ModelRc::from(self.cells_model.clone()));
        self.main.set_set_autostart(autostart::is_enabled());
        self.main.set_set_awake_alarms(s.awake_alarms);
        self.main.set_set_awake_timers(s.awake_timers);
        self.main.set_set_tray(s.close_to_tray);
        self.main.set_set_snooze(s.snooze_minutes as i32);
        self.main.set_info_text(
            format!(
                "Data file: {}\nSleep prevention blocks idle sleep only. Closing the lid or choosing Sleep still sleeps the PC.\nVersion {}",
                storage::data_file().display(),
                env!("CARGO_PKG_VERSION")
            )
            .into(),
        );
        self.main.set_timer_h(0);
        self.main.set_timer_m(5);
        self.main.set_timer_s(0);
        self.ring
            .set_snooze_text(format!("Snooze {} min", s.snooze_minutes).into());
        self.refresh_alarm_list();
        self.refresh_header();
        self.refresh_timer_view();
        self.refresh_sw_view();
        self.update_tip();
        self.update_awake();
    }

    fn save(&self) {
        let st = self.state.borrow();
        let _ = storage::save(&st.settings, &st.book);
    }

    fn toast(&self, text: &str) {
        self.main.set_toast(text.into());
        let weak = self.main.as_weak();
        self.toast_timer
            .start(TimerMode::SingleShot, Duration::from_secs(3), move || {
                if let Some(m) = weak.upgrade() {
                    m.set_toast("".into());
                }
            });
    }

    fn show_main(&self) {
        self.state.borrow_mut().main_visible = true;
        let _ = self.main.show();
        self.main.window().set_minimized(false);
        winutil::bring_to_front(WINDOW_TITLE);
        self.refresh_header();
        self.refresh_timer_view();
        self.refresh_sw_view();
        self.sync_fast();
    }

    fn hide_main(&self) {
        self.state.borrow_mut().main_visible = false;
        let _ = self.main.hide();
        self.sync_fast();
    }

    fn on_main_close(&self) -> CloseRequestResponse {
        let to_tray = self.state.borrow().settings.close_to_tray;
        if to_tray {
            self.state.borrow_mut().main_visible = false;
            self.sync_fast();
        } else {
            self.exit_app();
        }
        CloseRequestResponse::HideWindow
    }

    fn exit_app(&self) {
        let _ = slint::quit_event_loop();
    }

    fn cleanup(&self) {
        sound::stop();
        power::set_keep_awake(false);
        self.save();
    }

    fn on_tray(&self, cmd: TrayCmd) {
        match cmd {
            TrayCmd::Open => self.show_main(),
            TrayCmd::Stop => self.dismiss_ring(),
            TrayCmd::Exit => self.exit_app(),
        }
    }

    fn sync_fast(&self) {
        let want = {
            let st = self.state.borrow();
            st.main_visible && (st.countdown.is_running() || st.stopwatch.is_running())
        };
        if want != self.fast_on.get() {
            if want {
                self.fast.restart();
            } else {
                self.fast.stop();
            }
            self.fast_on.set(want);
        }
    }

    fn tick(&self) {
        let now_secs = clock::now_secs();
        let now = Instant::now();
        let mut texts: Vec<String> = Vec::new();
        let alarms_fired;
        {
            let mut st = self.state.borrow_mut();
            let rings = st.book.tick(now_secs);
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
            self.start_ring(texts);
        }
        let (visible, to_tray) = {
            let st = self.state.borrow();
            (st.main_visible, st.settings.close_to_tray)
        };
        if visible {
            if to_tray && self.main.window().is_minimized() {
                self.hide_main();
            } else {
                self.refresh_header();
                self.refresh_timer_view();
                self.refresh_sw_view();
            }
        }
        self.update_tip();
        self.update_awake();
        self.sync_fast();
    }

    fn refresh_header(&self) {
        let now = clock::now_local();
        let secs = now.to_secs();
        self.main
            .set_clock_text(format!("{:02}:{:02}:{:02}", now.hour, now.minute, now.second).into());
        self.main
            .set_date_text(clock::format_long_date(now.date).into());
        let next = self.state.borrow().book.next_event();
        match next {
            Some((t, label)) => {
                self.main
                    .set_next_text(clock::format_friendly(t, secs).into());
                let mut sub = format!("in {}", fmt_until(t - secs));
                if !label.is_empty() {
                    let short: String = label.chars().take(28).collect();
                    sub.push_str("  ·  ");
                    sub.push_str(&short);
                }
                self.main.set_next_sub(sub.into());
            }
            None => {
                self.main.set_next_text("No active alarms".into());
                self.main.set_next_sub("".into());
            }
        }
    }

    fn refresh_alarm_list(&self) {
        let now = clock::now_secs();
        let items: Vec<AlarmItem> = self
            .state
            .borrow()
            .book
            .alarms
            .iter()
            .map(|a| AlarmItem {
                time: format!("{:02}:{:02}", a.hour, a.minute).into(),
                label: a.label.clone().into(),
                detail: alarm_detail(a, now).into(),
                enabled: a.enabled,
            })
            .collect();
        self.alarms_model.set_vec(items);
    }

    fn after_alarm_change(&self) {
        self.save();
        self.refresh_alarm_list();
        self.refresh_header();
        self.update_tip();
        self.update_awake();
    }

    fn update_tip(&self) {
        let now = clock::now_secs();
        let tip = {
            let st = self.state.borrow();
            match st.book.next_event() {
                Some((t, label)) => {
                    let mut s = format!(
                        "{} - next: {}",
                        WINDOW_TITLE,
                        clock::format_friendly(t, now)
                    );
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
            let _ = self.tray.set_tooltip(Some(tip));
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

    fn start_ring(&self, texts: Vec<String>) {
        let (first, message, minutes) = {
            let mut st = self.state.borrow_mut();
            let first = st.ringing.is_empty();
            st.ringing.extend(texts);
            (first, st.ringing.join("\n"), st.settings.snooze_minutes)
        };
        self.ring.set_message(message.into());
        self.ring
            .set_snooze_text(format!("Snooze {} min", minutes).into());
        if first {
            power::wake_display();
        }
        let _ = self.ring.show();
        winutil::bring_to_front(RING_TITLE);
        sound::start_loop();
        self.update_awake();
    }

    fn dismiss_ring(&self) {
        self.state.borrow_mut().ringing.clear();
        sound::stop();
        let _ = self.ring.hide();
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
        let _ = self.ring.hide();
        self.refresh_header();
        self.update_tip();
        self.update_awake();
    }

    fn open_new(&self) {
        let now = clock::now_local();
        let mut date = now.date;
        let mut hour = now.hour + 1;
        if hour >= 24 {
            hour = 0;
            date = Date::from_days(date.days() + 1);
        }
        {
            let mut st = self.state.borrow_mut();
            st.form_date = date;
            st.cal_year = date.year;
            st.cal_month = date.month;
        }
        self.main.set_form_hour(hour as i32);
        self.main.set_form_minute(0);
        self.main.set_form_repeat(0);
        self.set_form_days(0);
        self.main.set_form_label("".into());
        self.main.set_form_error("".into());
        self.refresh_form_date();
        self.refresh_calendar();
        self.main.set_sheet_open(true);
    }

    fn close_new(&self) {
        self.main.set_sheet_open(false);
    }

    fn set_form_days(&self, mask: u8) {
        let m = &self.main;
        m.set_form_day0(mask & 1 != 0);
        m.set_form_day1(mask & 2 != 0);
        m.set_form_day2(mask & 4 != 0);
        m.set_form_day3(mask & 8 != 0);
        m.set_form_day4(mask & 16 != 0);
        m.set_form_day5(mask & 32 != 0);
        m.set_form_day6(mask & 64 != 0);
    }

    fn form_days(&self) -> u8 {
        let m = &self.main;
        let flags = [
            m.get_form_day0(),
            m.get_form_day1(),
            m.get_form_day2(),
            m.get_form_day3(),
            m.get_form_day4(),
            m.get_form_day5(),
            m.get_form_day6(),
        ];
        flags
            .iter()
            .enumerate()
            .fold(0u8, |acc, (i, on)| if *on { acc | (1 << i) } else { acc })
    }

    fn save_alarm(&self) {
        let hour = self.main.get_form_hour() as u32;
        let minute = self.main.get_form_minute() as u32;
        let repeat = Repeat::from_index(self.main.get_form_repeat() as usize);
        let label = self.main.get_form_label().to_string();
        let mask = self.form_days();
        let date = self.state.borrow().form_date;
        let now = clock::now_secs();
        let result = self
            .state
            .borrow_mut()
            .book
            .add(&label, date, hour, minute, repeat, mask, now);
        match result {
            Ok(_) => {
                self.main.set_sheet_open(false);
                self.after_alarm_change();
                self.toast("Alarm added");
            }
            Err(msg) => self.main.set_form_error(msg.into()),
        }
    }

    fn toggle_alarm(&self, index: i32) {
        let now = clock::now_secs();
        let result = self.state.borrow_mut().book.toggle(index as usize, now);
        if let Err(msg) = result {
            self.toast(&msg);
        }
        self.after_alarm_change();
    }

    fn delete_alarm(&self, index: i32) {
        self.state.borrow_mut().book.remove(index as usize);
        self.after_alarm_change();
    }

    fn refresh_form_date(&self) {
        let date = self.state.borrow().form_date;
        self.main
            .set_form_date_text(clock::format_long_date(date).into());
    }

    fn calendar_start(year: i32, month: u32) -> i64 {
        let first = Date::new(year, month, 1);
        first.days() - clock::weekday_from_days(first.days()) as i64
    }

    fn refresh_calendar(&self) {
        let (year, month, selected) = {
            let st = self.state.borrow();
            (st.cal_year, st.cal_month, st.form_date)
        };
        let today = clock::now_local().date;
        let start = App::calendar_start(year, month);
        let cells: Vec<CalCell> = (0..42)
            .map(|i| {
                let d = Date::from_days(start + i);
                CalCell {
                    text: d.day.to_string().into(),
                    in_month: d.month == month,
                    selected: d == selected,
                    today: d == today,
                }
            })
            .collect();
        self.cells_model.set_vec(cells);
        let name = clock::MONTH_LONG[(month.clamp(1, 12) - 1) as usize];
        self.main.set_cal_title(format!("{} {}", name, year).into());
    }

    fn cal_prev(&self) {
        {
            let mut st = self.state.borrow_mut();
            if st.cal_month == 1 {
                st.cal_month = 12;
                st.cal_year -= 1;
            } else {
                st.cal_month -= 1;
            }
        }
        self.refresh_calendar();
    }

    fn cal_next(&self) {
        {
            let mut st = self.state.borrow_mut();
            if st.cal_month == 12 {
                st.cal_month = 1;
                st.cal_year += 1;
            } else {
                st.cal_month += 1;
            }
        }
        self.refresh_calendar();
    }

    fn set_form_date(&self, date: Date) {
        {
            let mut st = self.state.borrow_mut();
            st.form_date = date;
            st.cal_year = date.year;
            st.cal_month = date.month;
        }
        self.refresh_form_date();
        self.refresh_calendar();
    }

    fn cal_pick(&self, index: i32) {
        let (year, month) = {
            let st = self.state.borrow();
            (st.cal_year, st.cal_month)
        };
        let date = Date::from_days(App::calendar_start(year, month) + index as i64);
        self.set_form_date(date);
    }

    fn cal_today(&self) {
        self.set_form_date(clock::now_local().date);
    }

    fn cal_tomorrow(&self) {
        let today = clock::now_local().date;
        self.set_form_date(Date::from_days(today.days() + 1));
    }

    fn timer_input_secs(&self) -> u64 {
        let h = self.main.get_timer_h().max(0) as u64;
        let m = self.main.get_timer_m().max(0) as u64;
        let s = self.main.get_timer_s().max(0) as u64;
        h * 3600 + m * 60 + s
    }

    fn refresh_timer_view(&self) {
        let now = Instant::now();
        let (idle, running, total_ms, remaining_ms) = {
            let st = self.state.borrow();
            (
                st.countdown.is_idle(),
                st.countdown.is_running(),
                st.countdown.total_ms(),
                st.countdown.remaining_ms(now),
            )
        };
        if idle {
            let secs = self.timer_input_secs();
            self.main.set_timer_text(fmt_countdown(secs * 1000).into());
            self.main.set_timer_sub("Ready".into());
            self.main.set_timer_arc(ring_arc(1.0).into());
        } else {
            self.main.set_timer_text(fmt_countdown(remaining_ms).into());
            let frac = if total_ms == 0 {
                0.0
            } else {
                remaining_ms as f64 / total_ms as f64
            };
            self.main.set_timer_arc(ring_arc(frac).into());
            if running {
                let end = clock::now_secs() + remaining_ms.div_ceil(1000) as i64;
                self.main
                    .set_timer_sub(format!("Ends at {}", clock::format_time(end)).into());
            } else {
                self.main.set_timer_sub("Paused".into());
            }
        }
        self.main.set_timer_idle(idle);
        self.main.set_timer_running(running);
    }

    fn timer_toggle(&self) {
        let now = Instant::now();
        let input = self.timer_input_secs();
        let mut rejected = false;
        {
            let mut st = self.state.borrow_mut();
            if st.countdown.is_running() {
                st.countdown.pause(now);
            } else {
                if st.countdown.is_idle() {
                    if input == 0 {
                        rejected = true;
                    } else {
                        st.countdown.set_total_secs(input);
                    }
                }
                if !rejected {
                    st.countdown.start(now);
                }
            }
        }
        if rejected {
            self.toast("Set a duration first");
        }
        self.refresh_timer_view();
        self.update_awake();
        self.sync_fast();
    }

    fn timer_reset(&self) {
        self.state.borrow_mut().countdown.reset();
        self.refresh_timer_view();
        self.update_awake();
        self.sync_fast();
    }

    fn timer_preset(&self, index: i32) {
        if !self.state.borrow().countdown.is_idle() {
            return;
        }
        let secs = PRESET_SECS.get(index as usize).copied().unwrap_or(0);
        self.main.set_timer_h((secs / 3600) as i32);
        self.main.set_timer_m(((secs % 3600) / 60) as i32);
        self.main.set_timer_s((secs % 60) as i32);
        self.refresh_timer_view();
    }

    fn timer_edited(&self) {
        self.refresh_timer_view();
    }

    fn refresh_sw_view(&self) {
        let now = Instant::now();
        let (running, ms) = {
            let st = self.state.borrow();
            (st.stopwatch.is_running(), st.stopwatch.elapsed_ms(now))
        };
        self.main.set_sw_text(fmt_stopwatch(ms).into());
        self.main.set_sw_running(running);
    }

    fn sw_toggle(&self) {
        let now = Instant::now();
        {
            let mut st = self.state.borrow_mut();
            if st.stopwatch.is_running() {
                st.stopwatch.pause(now);
            } else {
                st.stopwatch.start(now);
            }
        }
        self.refresh_sw_view();
        self.update_awake();
        self.sync_fast();
    }

    fn sw_lap(&self) {
        let lap = self.state.borrow_mut().stopwatch.lap(Instant::now());
        if let Some(l) = lap {
            self.laps_model.insert(
                0,
                LapItem {
                    number: l.number.to_string().into(),
                    lap: fmt_stopwatch(l.lap_ms).into(),
                    total: fmt_stopwatch(l.total_ms).into(),
                },
            );
        }
    }

    fn sw_reset(&self) {
        self.state.borrow_mut().stopwatch.reset();
        self.laps_model.set_vec(Vec::new());
        self.refresh_sw_view();
        self.update_awake();
        self.sync_fast();
    }

    fn setting_changed(&self, key: &str, value: bool) {
        match key {
            "autostart" => {
                if autostart::set_enabled(value).is_err() {
                    self.toast("Could not change the startup setting");
                }
                return;
            }
            "awake_alarms" => self.state.borrow_mut().settings.awake_alarms = value,
            "awake_timers" => self.state.borrow_mut().settings.awake_timers = value,
            "tray" => self.state.borrow_mut().settings.close_to_tray = value,
            _ => return,
        }
        self.save();
        self.update_awake();
    }

    fn snooze_changed(&self, minutes: i32) {
        if minutes <= 0 {
            return;
        }
        self.state.borrow_mut().settings.snooze_minutes = minutes as u32;
        self.main.set_set_snooze(minutes);
        self.ring
            .set_snooze_text(format!("Snooze {} min", minutes).into());
        self.save();
    }
}

pub fn run() {
    let start_hidden = std::env::args().any(|a| a == autostart::MINIMIZED_ARG);
    if !instance::acquire() {
        return;
    }
    autostart::refresh_path();
    let app = match App::new() {
        Ok(a) => a,
        Err(e) => {
            winutil::error_box(&format!("Failed to start: {}", e));
            return;
        }
    };
    APP.with(|cell| *cell.borrow_mut() = Some(app.clone()));
    if !start_hidden {
        app.show_main();
    }
    instance::listen(|| dispatch(TrayCmd::Open));
    let _ = slint::run_event_loop_until_quit();
    app.cleanup();
    APP.with(|cell| cell.borrow_mut().take());
}
