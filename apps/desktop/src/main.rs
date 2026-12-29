//! HDMI Data: sends files to a phone, and lets Claude Code use the phone's network, over an HDMI cable.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod i18n;
mod claude;
mod display;
mod output;
mod present;
mod single;

use i18n::{decimal, tr};
use hdmi_data_core::frame::{MAX_SIZE, PAY, PER_FRAME};
use gpui_kit::component::{ActiveTheme, Icon, Sizable, Theme, ThemeMode, TitleBar, alert::Alert, button::*, h_flex, progress::Progress, tab::{Tab, TabBar}, v_flex};
use gpui_kit::{prelude::FluentBuilder as _, *};
use output::{FileJob, Output, Status};
use std::{collections::VecDeque, path::{Path, PathBuf}, sync::{Arc, atomic::Ordering::Relaxed}, time::Duration};

#[derive(Clone)]
struct Item { path: PathBuf, name: SharedString, size: u64 }

struct Job { item: Item, file: Arc<FileJob> }

struct SendView {
    /// 0 = send files, 1 = Claude
    tab: usize,
    output: Arc<Output>,
    claude: claude::view::Panel,
    card: bool,
    job: Option<Job>,
    queue: VecDeque<Item>,
    /// Files already sent in this round, for the summary and for sending again.
    sent: Vec<Item>,
    error: Option<SharedString>,
}

/// Transfer figures at the time of drawing.
struct Progressing { percent: f32, sent: f64, speed: f64, left: f64 }

impl SendView {
    fn new(output: Arc<Output>, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            for tick in 0u32.. {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                if this.update(cx, |this, cx| this.tick(tick, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut view = SendView { tab: 0, output, claude: Default::default(), card: Self::prepare_card(), job: None, queue: VecDeque::new(), sent: vec![], error: None };
        if claude::was_enabled() && claude::is_paired() { view.enable_claude(true, false, cx); }
        view
    }

    /// Finds the card and switches it to transfer mode early, so dropped files start right away.
    fn prepare_card() -> bool {
        display::find_card().is_some_and(|c| {
            let _ = present::use_card_mode(&c); // errors are reported when sending
            true
        })
    }

    fn tick(&mut self, tick: u32, cx: &mut Context<Self>) {
        if tick % 5 == 0 {
            let more = single::take();
            if !more.is_empty() {
                self.tab = 0;
                self.send(&more, cx);
            }
        }
        if self.claude.link.is_some() {
            if tick % 10 == 0 { self.claude.sample(); }
            if tick % 3 == 0 { cx.notify(); }
        }
        if let Some(job) = &self.job {
            let status = job.file.status.lock().unwrap().clone();
            match status {
                Status::Failed(e) => {
                    self.error = Some(format!("{}: {}", job.item.name, tr(&e)).into());
                    self.job = None;
                    self.output.stop_file();
                    self.queue.clear();
                }
                Status::Sending if Self::finished(job) => {
                    let job = self.job.take().unwrap();
                    self.sent.push(job.item);
                    self.next();
                }
                _ => {}
            }
            cx.notify();
        } else if tick % 10 == 0 {
            let card = Self::prepare_card();
            if card != self.card {
                self.card = card;
                cx.notify();
            }
        }
    }

    /// The file link is one-way, so there is no telling how far the phone got: send 10% and 2 seconds extra, then stop.
    fn finished(job: &Job) -> bool {
        let s = &job.file;
        s.sent.load(Relaxed) as f64 >= s.needed.load(Relaxed) as f64 * 1.1 + 120.0
    }

    fn next(&mut self) {
        self.job = self.queue.pop_front().map(|item| Job { file: self.output.send_file(item.path.clone()), item });
        if self.job.is_none() { self.output.stop_file(); }
    }

    fn send(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        self.error = None;
        match paths.iter().map(|p| check(p)).collect::<Result<Vec<_>, _>>() {
            Err(e) => self.error = Some(e),
            Ok(items) => {
                self.queue.extend(items);
                if self.job.is_none() {
                    self.sent.clear();
                    self.next();
                }
            }
        }
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.queue.clear();
        self.next();
        self.card = display::find_card().is_some();
        cx.notify();
    }

    fn resend(&mut self, cx: &mut Context<Self>) {
        let paths: Vec<PathBuf> = self.sent.iter().map(|i| i.path.clone()).collect();
        self.send(&paths, cx);
    }

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(tr("Send").into()) });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                this.update(cx, |this, cx| this.send(&paths, cx)).ok();
            }
        })
        .detach();
    }

    fn progress(job: &Job) -> Progressing {
        let s = &job.file;
        let (sent, needed) = (s.sent.load(Relaxed) as f64, s.needed.load(Relaxed) as f64 * 1.02 + 2.0);
        let secs = s.started.lock().unwrap().map_or(0.0, |t| t.elapsed().as_secs_f64());
        let share = (sent / needed).min(1.0);
        let fps = if secs > 0.5 { sent / secs } else { 60.0 };
        Progressing {
            percent: (share * 100.0) as f32,
            sent: share * job.item.size as f64,
            speed: fps * (PER_FRAME * PAY) as f64,
            left: (needed - sent).max(0.0) / fps.max(1.0),
        }
    }

    fn render_idle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let done: Option<SharedString> = match &self.sent[..] {
            [] => None,
            [one] => Some(tr!("Sent {}", one.name).into()),
            many => Some(tr!("Sent {} files", many.len()).into()),
        };
        let icon = if done.is_some() { ("icons/circle-check.svg", cx.theme().success) } else { ("icons/file-up.svg", cx.theme().muted_foreground) };
        let hint = if done.is_some() { tr("When the phone says “File received”, everything arrived") } else { tr("Drop several files at once and they are sent one by one") };
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_4()
            .child(Icon::empty().path(icon.0).size_10().text_color(icon.1))
            .child(
                v_flex()
                    .items_center()
                    .gap_1()
                    .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).max_w_full().truncate().child(done.clone().unwrap_or(tr("Drop files here").into())))
                    .child(div().text_sm().text_color(cx.theme().muted_foreground).child(hint)),
            )
            .child(
                h_flex()
                    .gap_3()
                    .when(done.is_some(), |this| {
                        this.child(Button::new("resend").outline().large().label(tr("Send again")).on_click(cx.listener(|this, _, _, cx| this.resend(cx))))
                    })
                    .child(
                        Button::new("choose")
                            .primary()
                            .large()
                            .label(if done.is_some() { tr("Choose another file…") } else { tr("Choose files…") })
                            .on_click(cx.listener(|this, _, window, cx| this.choose(window, cx))),
                    ),
            )
    }

    fn render_job(&self, job: &Job, cx: &mut Context<Self>) -> impl IntoElement {
        let preparing = *job.file.status.lock().unwrap() == Status::Preparing;
        let p = Self::progress(job);
        let enough = p.percent >= 100.0;
        let muted = cx.theme().muted_foreground;
        let total = self.sent.len() + 1 + self.queue.len();
        let detail = if total > 1 { tr!("{}, file {} of {}", bytes(job.item.size as f64), self.sent.len() + 1, total) } else { bytes(job.item.size as f64).into() };
        let (title, hint) = if preparing {
            (tr("Preparing"), tr("Reading the file and waiting for the card to lock on."))
        } else if enough {
            (tr("Finishing"), tr("Sending a little extra in case the phone missed something, then stopping."))
        } else {
            (tr("Sending"), tr("The phone receives by itself while the HDMI Data app is running."))
        };
        v_flex()
            .flex_1()
            .justify_center()
            .gap_6()
            .child(
                v_flex()
                    .gap_1()
                    .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).truncate().child(job.item.name.clone()))
                    .child(div().text_sm().text_color(muted).child(detail)),
            )
            .child(
                v_flex()
                    .gap_3()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_end()
                            .child(div().text_base().child(title))
                            .when(!preparing, |this| this.child(div().text_3xl().font_weight(FontWeight::SEMIBOLD).child(format!("{}%", p.percent as u32)))),
                    )
                    .child(Progress::new("progress").loading(preparing).value(p.percent).accessibility_label(tr("Sending progress")))
                    .child(
                        h_flex()
                            .justify_between()
                            .text_sm()
                            .text_color(muted)
                            .h_5()
                            .when(!preparing, |this| {
                                this.child(format!("{} / {}", bytes(p.sent), bytes(job.item.size as f64)))
                                    .child(if enough { format!("{}/s", bytes(p.speed)).into() } else { tr!("{}/s, about {} left", bytes(p.speed), duration(p.left)) })
                            }),
                    ),
            )
            .child(div().text_sm().text_color(muted).min_h_10().child(hint))
            .child(
                h_flex()
                    .gap_3()
                    .child(Button::new("stop").large().outline().label(tr("Stop")).on_click(cx.listener(|this, _, _, cx| this.stop(cx))))
                    .child(div().text_sm().text_color(muted).child(tr("Drop more files to add them to the queue"))),
            )
    }
}

impl Render for SendView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = self.job.is_some() || self.card;
        let (dot, status) = if connected { (cx.theme().success, tr("Card connected")) } else { (cx.theme().warning, tr("Card not found")) };
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                TitleBar::new().child(
                    h_flex()
                        .w_full()
                        .pr_3()
                        .gap_2()
                        .child(logo(cx))
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("HDMI Data"))
                        .child(div().flex_1())
                        .when_some(self.claude.badge(cx), |this, (dot, text)| {
                            this.child(div().size_2().rounded_full().bg(dot))
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).pr_2().child(text))
                        })
                        .child(div().size_2().rounded_full().bg(dot))
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(status)),
                ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .p_4()
                    .gap_3()
                    .child(
                        h_flex().gap_2().child(div().flex_1().child(TabBar::new("tabs")
                            .segmented()
                            .selected_index(self.tab)
                            .on_click(cx.listener(|this, i: &usize, _, cx| {
                                this.tab = *i;
                                cx.notify();
                            }))
                            .child(Tab::new().label(tr("Send files")))
                            .child(Tab::new().label("Claude"))))
                            .child(Button::new("language").ghost().small().label(i18n::other()).on_click(cx.listener(|this, _, _, cx| {
                                i18n::switch();
                                this.error = None; // it was written in the old language
                                cx.notify();
                            }))),
                    )
                    .when_some(self.error.clone(), |this, e| {
                        this.child(Alert::error("error", e).on_close(cx.listener(|this, _, _, cx| {
                            this.error = None;
                            cx.notify();
                        })))
                    })
                    .when(!connected, |this| this.child(Alert::warning("no-card", tr("HDMI card not found. Plug HDMI into the graphics card and the card's USB into the phone."))))
                    .map(|this| if self.tab == 1 { this.child(div().flex_1().min_h_0().child(self.render_claude(cx))) } else { this.child(
                        v_flex()
                            .id("drop")
                            .flex_1()
                            .p_6()
                            .rounded(cx.theme().radius_lg)
                            .border_2()
                            .border_color(cx.theme().border)
                            .when(self.job.is_none(), |this| this.border_dashed())
                            .drag_over::<ExternalPaths>(|style, _, _, cx| style.bg(cx.theme().drop_target).border_color(cx.theme().primary))
                            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| this.send(paths.paths(), cx)))
                            .map(|this| match &self.job {
                                Some(job) => this.child(self.render_job(job, cx)),
                                None => this.child(self.render_idle(cx)),
                            }),
                    ) }),
            )
    }
}

/// A 3×3 grid, the same shape as the phone app's icon.
fn logo(cx: &App) -> impl IntoElement {
    v_flex().gap(px(1.)).children((0..3).map(|i| {
        h_flex().gap(px(1.)).children((0..3).map(move |j| div().size(px(4.)).rounded(px(1.)).bg(if (i + j) % 2 == 0 { cx.theme().primary } else { cx.theme().border })))
    }))
}

/// Colours shared with the phone app.
fn brand(window: &mut Window, cx: &mut App) {
    Theme::change(ThemeMode::Dark, Some(window), cx);
    let c = |v: u32| -> Hsla { rgb(v).into() };
    Theme::update(cx, |t| {
        t.background = c(0x0E1B16);
        t.title_bar = c(0x12231C);
        t.title_bar_border = c(0x1D3329);
        t.foreground = c(0xE6F2EA);
        t.muted_foreground = c(0x9DB8A8);
        t.border = c(0x2F5241);
        t.primary = c(0xB8EE4A);
        t.primary_hover = c(0xC6F56A);
        t.primary_active = c(0xA3D63A);
        t.primary_foreground = c(0x0E1B16);
        t.button_primary = t.primary;
        t.button_primary_hover = t.primary_hover;
        t.button_primary_active = t.primary_active;
        t.button_primary_foreground = t.primary_foreground;
        t.progress_bar = c(0xB8EE4A);
        t.drop_target = c(0x1D3329);
        t.success = c(0xB8EE4A);
        t.tab_bar_segmented = c(0x1D3329);
        t.tab_active = c(0x2F5241);
        t.tab_active_foreground = c(0xE6F2EA);
    });
}

fn check(path: &Path) -> Result<Item, SharedString> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let meta = std::fs::metadata(path).map_err(|e| tr!("Could not read {}: {}", name, e))?;
    if meta.is_dir() {
        return Err(tr!("{} is a folder. Put it in a zip file and send that.", name));
    }
    if meta.len() > MAX_SIZE {
        return Err(tr!("{} is {}. The phone app accepts files up to 1 GB.", name, bytes(meta.len() as f64)));
    }
    Ok(Item { path: path.to_path_buf(), name: name.into(), size: meta.len() })
}

fn bytes(v: f64) -> String {
    let (n, unit) = match v {
        v if v >= 1e9 => (v / 1e9, "GB"),
        v if v >= 1e6 => (v / 1e6, "MB"),
        v if v >= 1e3 => (v / 1e3, "KB"),
        v => return format!("{} B", v as u64),
    };
    format!("{} {unit}", decimal(n))
}

fn duration(secs: f64) -> SharedString {
    let s = secs.ceil() as u64;
    if s < 60 { tr!("{} s", s) } else { tr!("{} min {} s", s / 60, s % 60) }
}

fn main() {
    let mut args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect(); // files dropped on the app icon
    let claude = args.iter().position(|a| a == "--claude").map(|i| args.remove(i)).is_some(); // start with Claude on
    i18n::init();
    if !single::claim(&args) { return; }
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        let output = Arc::new(Output::new());
        let closing = output.clone();
        cx.on_window_closed(move |cx, _| if cx.windows().is_empty() {
            closing.shutdown();
            present::restore_card_mode();
            cx.quit()
        }).detach();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(600.), px(580.)), cx)),
            window_min_size: Some(size(px(520.), px(460.))),
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            window.activate_window();
            window.set_window_title("HDMI Data");
            brand(window, cx);
            cx.new(|cx| {
                let mut view = SendView::new(output, cx);
                if !args.is_empty() { view.send(&args, cx); }
                if claude {
                    view.tab = 1;
                    if view.claude.link.is_none() { view.enable_claude(true, false, cx); }
                }
                view
            })
        })
        .detach_and_log_err(cx);
    });
}

#[cfg(test)]
mod tests {
    use super::{bytes, check, duration}; // no glob import: gpui has its own test macro

    #[test]
    fn formats_numbers() {
        assert_eq!(bytes(999.0), "999 B");
        assert_eq!(bytes(20_834_547.0), "20.8 MB");
        assert_eq!(duration(59.2), "1 min 0 s");
    }

    #[test]
    fn rejects_bad_input() {
        assert!(check(&std::env::temp_dir()).err().unwrap().contains("zip"));
        assert!(check("no-such-file".as_ref()).is_err());
    }
}
